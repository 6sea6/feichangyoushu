r"""Comprehensive unit & offline replay tests for Retrieval V3 pipeline upgrades.

Covers:
  1. 6-volume curriculum lint, downward undirected cross-grade guard, multi-part concept & task_kind
     firewalls, boilerplate reject ban, and part-level transitivity contradictions (lint_edges.py).
  2. Unified Rust-parity scope extraction (scopes.py) and MathML/SVG + per-part edge card budget (math_text.py).
  3. Zero-eval exact SymPy symbolic reference comparison & multi-part per-scope alignment (symbolic_compare.py).
  4. Multimodal build_verify_jobs, grade/chapter-scoped micro-catalog, preflight_audit injection,
     inline draft_attribution, V3 hydration (120 models, 4 domains, canonical goals, 34 intents, 60 tags),
     and Rust preclassify gating (package_content.py).
  5. Prototype-first symmetric cluster edge routing & guarded expansion, anti-summary-echo card order,
     same-session 0-attachment format_fix (web_runner.py), and Drive URL default gating (run_package_v2.py).
  6. upgrade_bank_v3.py deterministic V2->V3 migration, ws_minus_holdout builder, stratified blind sample,
     C:-drive guard, and blocked=true circuit breaker.

All temporary files stay strictly under D:\Lab\1\.build or F:\LAB\AGENT\antigravity\scratch\v3_upgrade\pipeline.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import sqlite3
import sys
import unittest
from unittest.mock import patch

from PIL import Image

PIPE_DIR = Path(__file__).resolve().parents[1]
if str(PIPE_DIR) not in sys.path:
    sys.path.insert(0, str(PIPE_DIR))

SCRATCH_ROOT = Path(r"F:\LAB\AGENT\antigravity\scratch\v3_upgrade\pipeline\unit_tests")


def tearDownModule() -> None:
    if SCRATCH_ROOT.exists():
        shutil.rmtree(SCRATCH_ROOT, ignore_errors=True)


def _fresh_dir(name: str) -> Path:
    d = SCRATCH_ROOT / name
    if d.exists():
        shutil.rmtree(d)
    d.mkdir(parents=True, exist_ok=True)
    return d


class TestV3LintScopesAndMathText(unittest.TestCase):
    def test_six_volume_forward_and_undirected_downward_firewalls(self) -> None:
        from lint_edges import is_forward_cross_grade, lint_entries

        profiles = {
            "q_7b": {
                "source_key": "q_7b",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:7b:7.2"],
                "parts": [{"scope": "整题", "goal": "angle", "model_id": "angle_chasing"}],
            },
            "q_8a": {
                "source_key": "q_8a",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:8a:14.2"],
                "parts": [{"scope": "整题", "goal": "prove", "model_id": "triangle_congruence"}],
            },
            "q_9a": {
                "source_key": "q_9a",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:9a:27.2"],
                "parts": [{"scope": "整题", "goal": "prove", "model_id": "triangle_congruence"}],
            },
            "q_multi": {
                "source_key": "q_multi",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:8a:14.2", "pep:8b:20.1"],
                "parts": [
                    {"scope": "第（1）问", "goal": "prove", "model_id": "triangle_congruence", "part_curriculum_nodes": ["pep:8a:14.2"]},
                    {"scope": "第（2）问", "goal": "definition", "model_id": "geometry_concepts", "part_curriculum_nodes": ["pep:8b:20.1"]},
                ],
            },
            "q_recog": {
                "source_key": "q_recog",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:8a:14.2"],
                "parts": [{"scope": "整题", "goal": "recognize", "model_id": "congruence_criteria"}],
            },
        }
        # 7b -> 8a and 8a -> 9a detected across all 6 volumes
        self.assertEqual(is_forward_cross_grade(profiles["q_7b"], profiles["q_8a"]), (True, "7b->8a"))
        self.assertEqual(is_forward_cross_grade(profiles["q_8a"], profiles["q_9a"]), (True, "8a->9a"))
        # Part-level curriculum_nodes on q_multi 第（1）问 is 8a, so q_8a -> q_multi 第（1）问 is NOT cross-grade!
        self.assertEqual(is_forward_cross_grade(profiles["q_8a"], profiles["q_multi"], "整题", "第（1）问"), (False, ""))
        self.assertEqual(is_forward_cross_grade(profiles["q_8a"], profiles["q_multi"], "整题", "第（2）问"), (True, "8a->8b"))

        base_edge = {
            "source_scope": "整题",
            "target_scope": "整题",
            "tier": "variant",
            "reason_zh": "两题均采用三角形全等判定与对应边角转化推导结论。",
            "diff_zh": "本题：给等边条件；候选题：给角平分线条件。",
        }
        # Forward 7b -> 8a blocked in strict_v3
        rep_fwd = lint_entries([{**base_edge, "source_key": "q_7b", "target_key": "q_8a"}], profiles, strict_v3=True)
        self.assertIn("cross_grade_forward_default", rep_fwd["error_types"])

        # Downward 9a -> 8a undirected (directed=False) blocked as undirected_cross_grade_leak in strict_v3!
        rep_down_undir = lint_entries(
            [{**base_edge, "source_key": "q_9a", "target_key": "q_8a", "directed": False}],
            profiles,
            strict_v3=True,
        )
        self.assertIn("undirected_cross_grade_leak", rep_down_undir["error_types"])

        # Downward 9a -> 8a with directed=True passes cleanly!
        rep_down_dir = lint_entries(
            [{**base_edge, "source_key": "q_9a", "target_key": "q_8a", "directed": True}],
            profiles,
            strict_v3=True,
        )
        self.assertEqual(rep_down_dir["error_count"], 0)

        # Multi-part whole scope mixing prove + definition -> caught by concept_firewall (fixes all(...) bypass!)
        rep_mix = lint_entries(
            [{**base_edge, "source_key": "q_multi", "source_scope": "整题", "target_key": "q_8a", "target_scope": "整题"}],
            profiles,
            strict_v3=True,
        )
        self.assertIn("concept_firewall", rep_mix["error_types"])

        # recognize vs operational -> task_kind_firewall error in strict_v3
        rep_tk = lint_entries(
            [{**base_edge, "source_key": "q_recog", "target_key": "q_8a"}],
            profiles,
            strict_v3=True,
        )
        self.assertIn("task_kind_firewall", rep_tk["error_types"])

        # Boilerplate reject reason -> error in strict_v3
        rep_bp = lint_entries(
            [
                {
                    **base_edge,
                    "source_key": "q_8a",
                    "target_key": "q_recog",
                    "tier": "reject",
                    "reason_zh": "已核对题面、批准图与解析，当前题对没有足够一致的核心构造或任务，暂不配练。",
                }
            ],
            profiles,
            strict_v3=True,
        )
        self.assertIn("boilerplate_reject_reason", rep_bp["error_types"])

    def test_transitivity_contradiction_detection(self) -> None:
        from lint_edges import check_graph_transitivity

        edges = [
            {"source_key": "a", "source_scope": "整题", "target_key": "b", "target_scope": "整题", "tier": "equivalent"},
            {"source_key": "b", "source_scope": "整题", "target_key": "c", "target_scope": "整题", "tier": "equivalent"},
            {"source_key": "a", "source_scope": "整题", "target_key": "c", "target_scope": "整题", "tier": "reject"},
        ]
        issues = check_graph_transitivity(edges)
        self.assertEqual(len(issues), 1)
        self.assertEqual(issues[0]["code"], "transitivity_contradiction")
        self.assertEqual(issues[0]["edge"], ["a", "整题", "c", "整题"])

    def test_scopes_rust_parity_and_math_text_edge_card_budget(self) -> None:
        from math_text import format_solution_for_edge_card, html_to_readable
        from scopes import native_original_scopes

        # Figure refs (图①、图②) and MCQ options must NOT create fake sub-parts; step list must NOT split!
        q_fig_mcq = {
            "pages": [
                {
                    "html": (
                        "<p>如图①、图②所示，步骤如下：（1）连接AB；（2）作垂线。下列说法正确的是（）</p>"
                        '<div class="options"><div class="option">A. （1）正确</div><div class="option">B. （2）正确</div></div>'
                    )
                }
            ]
        }
        self.assertEqual(native_original_scopes(q_fig_mcq), ["整题"])

        # True 2-part question with nested ①② and back-reference "如（1）中"
        q_true_multi = {
            "pages": [
                {
                    "html": (
                        "<p>已知△ABC。</p>"
                        "<p>（1）求证AB=AC；</p>"
                        "<p>（2）在（1）的条件下，分别求：①AD的长；②△ABD的面积。</p>"
                    )
                }
            ]
        }
        self.assertEqual(native_original_scopes(q_true_multi), ["第（1）问", "第（2）问·①", "第（2）问·②"])

        # Rust scopes.rs parity regressions (#29 #4): newline/colon boundary, spaced parens, inline 式(1), sup/sub masking, V3 collapse fields
        from scopes import collapse_parts_to_whole

        self.assertEqual(
            native_original_scopes({"pages": [{"html": "<p>如图：</p><p>（1）求证AB=CD；</p><p>（2）求∠A。</p>"}]}),
            ["第（1）问", "第（2）问"],
        )
        self.assertEqual(
            native_original_scopes({"pages": [{"html": "<p>方法同：</p><p>（1）求证AB=CD；</p><p>（2）求∠A。</p>"}]}),
            ["第（1）问", "第（2）问"],
        )
        self.assertEqual(
            native_original_scopes({"pages": [{"html": "<p>( 1 ) 求值；( 2 ) 证明。</p>"}]}),
            ["第（1）问", "第（2）问"],
        )
        self.assertEqual(
            native_original_scopes({"pages": [{"html": "<p>将式（1）代入求值。</p>"}]}),
            ["整题"],
        )
        self.assertEqual(
            native_original_scopes({"pages": [{"html": "<p>分解因式：（1）x^2-1；（2）x^2-4。</p>"}]}),
            ["第（1）问", "第（2）问"],
        )
        self.assertEqual(
            native_original_scopes({"pages": [{"html": "<p>已知 x<sup>(1)</sup>=2，求 x。</p>"}]}),
            ["整题"],
        )
        collapsed = collapse_parts_to_whole(
            [
                {
                    "scope": "第（1）问",
                    "goal": "prove",
                    "model_id": "triangle_congruence",
                    "secondary_models": [],
                    "solution_summary": "由SAS证全等。",
                    "anchors": [],
                    "taxonomy_intents": ["congruence_test"],
                    "technique_tags": ["sas_congruence"],
                    "part_curriculum_nodes": ["pep:8a:14.2"],
                    "attribution_source": "llm_audit",
                },
                {
                    "scope": "第（2）问",
                    "goal": "length",
                    "model_id": "triangle_congruence",
                    "secondary_models": [],
                    "solution_summary": "由对应边相等求长。",
                    "anchors": [],
                    "taxonomy_intents": ["congruence_test"],
                    "technique_tags": ["corresponding_parts"],
                    "part_curriculum_nodes": ["pep:8a:14.3"],
                    "attribution_source": "local_rule",
                },
            ]
        )
        self.assertEqual(collapsed["technique_tags"], ["sas_congruence", "corresponding_parts"])
        self.assertEqual(collapsed["part_curriculum_nodes"], ["pep:8a:14.2", "pep:8a:14.3"])
        self.assertEqual(collapsed["attribution_source"], "llm_audit")

        # MathML <mover>/<mphantom>/<svg><title> fidelity
        mml = (
            '<math><mover><mi>AB</mi><mo>→</mo></mover><mo>+</mo><mphantom><mn>99</mn></mphantom>'
            '<mover><mrow><mi>C</mi><mi>D</mi></mrow><mo>¯</mo></mover></math>'
            '<svg><title>等腰直角三角形ABC</title></svg>'
        )
        readable = html_to_readable(mml)
        self.assertIn("vec(AB)", readable)
        self.assertIn("overline(CD)", readable)
        self.assertNotIn("99", readable)
        self.assertIn("等腰直角三角形ABC", readable)

        # format_solution_for_edge_card never amputates 第（2）问 / 第（3）问 when 第（1）问 is very long!
        long_p1 = "（1）" + "由全等三角形对应边相等及勾股定理展开推导可得" * 60
        p2 = "（2）关键结论：作辅助线CF垂直平分AB得CF=4√3."
        p3 = "（3）终问结论：最小值BM+MN=9.6."
        sol_html = f'<div class="answer-solution"><p>{long_p1}</p><p>{p2}</p><p>{p3}</p></div>'
        card_sol = format_solution_for_edge_card(sol_html, is_html=True, max_total_chars=900, min_per_part=200)
        self.assertIn("CF=4√3", card_sol)
        self.assertIn("BM+MN=9.6", card_sol)


class TestV3SymbolicCompareAndAttribution(unittest.TestCase):
    def test_symbolic_compare_extended_and_multipart_alignment(self) -> None:
        from package_content import compare_question_reference
        from symbolic_compare import parse_symbolic_math

        # Security: injection string fails closed to None (zero eval)
        self.assertIsNone(parse_symbolic_math("__import__('os').system('echo pwn')"))

        # Factoring with numeric GCF 2(x+1) vs 2x+2 on factorization stem
        r_gcf_ok = compare_question_reference(
            question_type="填空题",
            stem_text="因式分解：2x+2=____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>2(x+1)</p></div>',
            reference_answer_html="<p>2(1+x)</p>",
        )
        self.assertEqual(r_gcf_ok["scope_verdicts"]["整题"]["verdict"], "agree")

        # ± expansion matching unordered 或 set + unit synonym
        r_pm = compare_question_reference(
            question_type="填空题",
            stem_text="x的值为____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>±2√3 cm</p></div>',
            reference_answer_html="<p>-2√3 厘米 或 2√3 厘米</p>",
        )
        self.assertEqual(r_pm["scope_verdicts"]["整题"]["verdict"], "agree")

        # Coordinate & inequality equivalence
        r_coord = compare_question_reference(
            question_type="填空题",
            stem_text="点P坐标为____；取值范围为____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>(-1/2, 3)；x≥-1</p></div>',
            reference_answer_html="<p>(-0.5, 3)；-1≤x</p>",
        )
        self.assertEqual(r_coord["scope_verdicts"]["整题"]["verdict"], "agree")

        # Multi-part per-scope alignment: part 1 calculation agrees symbolically; part 2 proof stays uncertain!
        r_multi = compare_question_reference(
            question_type="解答题",
            stem_text="<p>（1）化简求值：2a+3a；（2）求证AB=CD。</p>",
            scopes=["第（1）问", "第（2）问"],
            blind_answer_html='<div class="answer-solution"><p>（1）解：原式=5a.</p><p>（2）证明：由SAS得AB=CD.</p></div>',
            reference_answer_html="<p>（1）5a</p><p>（2）证明略</p>",
        )
        self.assertEqual(r_multi["scope_verdicts"]["第（1）问"]["verdict"], "agree")
        self.assertEqual(r_multi["scope_verdicts"]["第（2）问"]["verdict"], "uncertain")

    def test_multimodal_verify_scoped_catalog_preflight_inline_v3_hydration_and_preclassify_triage(self) -> None:
        from common import digest
        from package_content import (
            build_classify_jobs,
            build_scoped_classify_catalog,
            build_solve_jobs,
            build_verify_jobs,
            freeze_blind_outputs,
            hydrate_and_validate_classification,
            triage_attribution_with_preclassify,
        )

        d = _fresh_dir("v3_content_flow")
        assets_dir = d / "ws/assets"
        assets_dir.mkdir(parents=True)
        fig_p = assets_dir / "diag1.png"
        Image.new("RGB", (100, 80), (240, 240, 240)).save(fig_p, "PNG")
        fig_sha = digest(fig_p)

        # 1. Multimodal build_verify_jobs attaches rendered PNG & records 题图附件!
        blind_lock = {
            "items": {
                "k_img": {"answer_html": "<p>证明略</p>", "answer_html_sha256": "1" * 64},
            }
        }
        sealed_refs = {"k_img": {"reference_answer_html": "<p>参考证明</p>"}}
        local_cmp = {"k_img": {"has_reference": True, "scope_verdicts": {"整题": {"verdict": "uncertain"}}}}
        exp_by_key = {
            "k_img": {
                "id": 1,
                "source_key": "k_img",
                "content_digest": "a" * 64,
                "asset_hashes": {"assets/diag1.png": fig_sha},
                "pages": [{"html": '<p>如图，求证。</p><img src="assets/diag1.png" alt="图1"/>'}],
            }
        }
        v_jobs, _ = build_verify_jobs(
            work_dir=d / "vwork",
            blind_lock=blind_lock,
            sealed_refs=sealed_refs,
            local_compare=local_cmp,
            exp_by_key=exp_by_key,
            data_dir=d / "ws",
        )
        self.assertEqual(len(v_jobs), 1)
        self.assertEqual(v_jobs[0].metadata["image_attachment_count"], 1)
        self.assertEqual(len(v_jobs[0].files), 2)  # packet.md + PNG!
        pkt_txt = Path(v_jobs[0].files[0]["path"]).read_text(encoding="utf-8")
        self.assertIn("题图附件", pkt_txt)

        # 2. Scoped catalog trims to inferred volume + prerequisite volume & strips edition/volume nodes!
        curr_info = {
            "nodes_sha256": "f" * 64,
            "count": 5,
            "valid_ids": ["pep:7a:vol", "pep:7b:7.1", "pep:8a:14.2", "pep:8b:20.1", "pep:9b:30.1"],
            "teachable_ids": ["pep:7b:7.1", "pep:8a:14.2", "pep:8b:20.1", "pep:9b:30.1"],
            "kind_by_id": {
                "pep:7a:vol": "volume",
                "pep:7b:7.1": "section",
                "pep:8a:14.2": "section",
                "pep:8b:20.1": "section",
                "pep:9b:30.1": "section",
            },
            "hierarchy": [
                {"id": "pep:7a:vol", "volume": "7a", "kind": "volume", "path_zh": "七上"},
                {"id": "pep:7b:7.1", "volume": "7b", "kind": "section", "path_zh": "相交线"},
                {"id": "pep:8a:14.2", "volume": "8a", "kind": "section", "path_zh": "全等判定"},
                {"id": "pep:8b:20.1", "volume": "8b", "kind": "section", "path_zh": "勾股定理"},
                {"id": "pep:9b:30.1", "volume": "9b", "kind": "section", "path_zh": "反比例函数"},
            ],
        }
        cat = build_scoped_classify_catalog(
            curriculum_info=curr_info,
            items=[{"source_key": "course:g8-term2-w1:q1", "chapter": "第20章", "lesson": "20.1"}],
            dest=d / "scoped_cat.md",
        )
        cat_txt = Path(cat["path"]).read_text(encoding="utf-8")
        self.assertIn("pep:8b:20.1", cat_txt)
        self.assertIn("pep:8a:14.2", cat_txt)  # prerequisite volume included
        self.assertNotIn("pep:9b:30.1", cat_txt)  # unrelated 9b pruned
        self.assertNotIn("pep:7a:vol", cat_txt)  # non-teachable volume stripped
        self.assertIn("statistics", cat_txt)

        # 3. Inline draft_attribution in build_solve_jobs uses 0 extra attachments & freezes cleanly
        solve_dir = d / "solve_inline"
        q_md = solve_dir / "public/batches/b1/questions.md"
        q_md.parent.mkdir(parents=True, exist_ok=True)
        q_md.write_text("# Q1", encoding="utf-8")
        (solve_dir / "batches").mkdir(parents=True, exist_ok=True)
        (solve_dir / "batches/manifest.json").write_text(
            json.dumps(
                [
                    {
                        "batch_id": "b1",
                        "count": 1,
                        "qids": [1],
                        "questions": [
                            {
                                "qid": 1,
                                "source_key": "course:g8-term1-w1:q1",
                                "question_type": "填空题",
                                "scopes_hint": ["整题"],
                                "need_draw": False,
                            }
                        ],
                        "upload_files": [{"path": str(q_md), "sha256": digest(q_md)}],
                    }
                ]
            ),
            encoding="utf-8",
        )
        s_jobs = build_solve_jobs(work_dir=solve_dir, curriculum_info=curr_info, include_draft_attribution=True)
        self.assertEqual(len(s_jobs[0].files), 2)  # 0 extra attachment slots!
        self.assertIn("draft_attribution", s_jobs[0].prompt)
        locked = freeze_blind_outputs(
            work_dir=solve_dir,
            batch_outputs={
                "b1": {
                    "batch_id": "b1",
                    "answers": [
                        {
                            "qid": 1,
                            "source_key": "course:g8-term1-w1:q1",
                            "answer_html": '<div class="answer-key"><p>5</p></div><div class="answer-solution"><p>解：得5.</p></div>',
                            "scope_conclusions": [],
                            "self_check": {"verified": True},
                            "draft_attribution": {
                                "domain": "algebra",
                                "curriculum_nodes": ["pep:8a:14.2"],
                                "parts": [
                                    {
                                        "scope": "整题",
                                        "goal": "calculate",
                                        "model_id": "scientific_notation",
                                        "secondary_models": [],
                                        "solution_summary": "科学记数法转换。",
                                        "taxonomy_intents": [],
                                    }
                                ],
                            },
                        }
                    ],
                    "figure_specs": [],
                }
            },
        )
        self.assertIn("draft_attribution", locked["items"]["course:g8-term1-w1:q1"])

        # 4. V3 hydration: version=3, canonical goals, default_taxonomy_intents auto-enforced, technique_tags, edition/volume rejected
        exp_by_id = {
            1: {
                "id": 1,
                "source_key": "k_stat",
                "expected_revision": 1,
                "profile_revision": 1,
                "content_digest": "a" * 64,
                "asset_hashes": {},
                "answer_digest": "b" * 64,
                "pages": [{"html": "<p>求平均数和方差。</p>"}],
            }
        }
        ready_by_key = {
            "k_stat": {
                "qid": 1,
                "source_key": "k_stat",
                "question_type": "填空题",
                "chapter": "第24章",
                "lesson": "24.1",
                "answer_html": '<div class="answer-key"><p>5</p></div>',
                "approved_images": [],
            }
        }
        verdicts = {
            "k_stat": {
                "origin": "no_reference_solve",
                "verification": "self_checked",
                "max_status": "usable",
                "reasons": [],
                "provenance_summary": "自检",
            }
        }
        raw_v3 = [
            {
                "qid": 1,
                "source_key": "k_stat",
                "domain": "statistics",
                "curriculum_nodes": ["pep:8b:20.1"],
                "status": "usable",
                "reasons": [],
                "parts": [
                    {
                        "scope": "整题",
                        "goal": "calculate",
                        "model_id": "data_central_dispersion",
                        "secondary_models": [],
                        "technique_tags": ["mean_median_variance"],
                        "part_curriculum_nodes": ["pep:8b:20.1"],
                        "attribution_source": "llm_audit",
                        "solution_summary": "计算数据样本的平均数与方差。",
                        "anchors": [],
                        "taxonomy_intents": [],  # auto-enforced from seed default_taxonomy_intents!
                    }
                ],
            }
        ]
        v3_sc = hydrate_and_validate_classification(
            raw_entries=raw_v3,
            ready_by_key=ready_by_key,
            exp_by_id=exp_by_id,
            verdicts_by_key=verdicts,
            valid_curriculum_ids=set(curr_info["valid_ids"]),
            semantic_version=3,
            curriculum_kind_by_id=curr_info["kind_by_id"],
        )
        self.assertEqual(v3_sc["version"], 3)
        part0 = v3_sc["entries"][0]["parts"][0]
        self.assertIn("statistical_measures", part0["taxonomy_intents"])
        self.assertEqual(part0["technique_tags"], ["mean_median_variance"])
        self.assertNotIn("variants", part0)

        # Reject non-teachable volume node in V3
        with self.assertRaises(ValueError):
            hydrate_and_validate_classification(
                raw_entries=[{**raw_v3[0], "curriculum_nodes": ["pep:7a:vol"]}],
                ready_by_key=ready_by_key,
                exp_by_id=exp_by_id,
                verdicts_by_key=verdicts,
                valid_curriculum_ids=set(curr_info["valid_ids"]),
                semantic_version=3,
                curriculum_kind_by_id=curr_info["kind_by_id"],
            )

        # 5. Preclassify gating & preflight_audit injection
        ready_triage = [
            {
                **ready_by_key["k_stat"],
                "source_key": "k_auto",
                "qid": 1,
                "draft_attribution": {
                    "domain": "statistics",
                    "curriculum_nodes": ["pep:8b:20.1"],
                    "parts": [
                        {
                            "scope": "整题",
                            "goal": "calculate",
                            "model_id": "data_central_dispersion",
                            "secondary_models": [],
                            "solution_summary": "直接计算平均数与方差。",
                            "taxonomy_intents": ["statistical_measures"],
                        }
                    ],
                },
            },
            {
                **ready_by_key["k_stat"],
                "source_key": "k_flag",
                "qid": 2,
                "draft_attribution": {
                    "domain": "statistics",
                    "curriculum_nodes": ["pep:8b:20.1"],
                    "parts": [
                        {
                            "scope": "整题",
                            "goal": "calculate",
                            "model_id": "data_central_dispersion",
                            "secondary_models": [],
                            "solution_summary": "直接计算平均数与方差。",
                            "taxonomy_intents": ["statistical_measures"],
                        }
                    ],
                },
            },
        ]
        exp_triage = {1: {**exp_by_id[1], "id": 1, "source_key": "k_auto"}, 2: {**exp_by_id[1], "id": 2, "source_key": "k_flag"}}
        pc_map = {
            "k_auto": {
                "confidence_band": "high",
                "needs_llm": False,
                "has_images": False,
                "domain": "statistics",
                "curriculum_nodes": ["pep:8b:20.1"],
                "parts": [{"scope": "整题", "suggested_model_id": "data_central_dispersion", "suggested_goal": "calculate"}],
            },
            "k_flag": {
                "confidence_band": "high",
                "needs_llm": False,
                "has_images": False,
                "domain": "statistics",
                "curriculum_nodes": ["pep:8b:20.1"],
                "parts": [{"scope": "整题", "suggested_model_id": "data_central_dispersion", "suggested_goal": "calculate"}],
            },
        }
        pf_map = {"k_flag": {"hard_flags": ["missing_stem_figure"], "soft_flags": []}}
        triage_res = triage_attribution_with_preclassify(
            ready_answers=ready_triage,
            exp_by_id=exp_triage,
            verdicts_by_key={"k_auto": verdicts["k_stat"], "k_flag": verdicts["k_stat"]},
            valid_curriculum_ids=set(curr_info["teachable_ids"]),
            preclassify_by_key=pc_map,
            preflight_by_key=pf_map,
        )
        self.assertEqual([e["source_key"] for e in triage_res["auto_accepted_entries"]], ["k_auto"])
        self.assertEqual([a["source_key"] for a in triage_res["needs_audit_answers"]], ["k_flag"])

        # Regression (#29 #2): NEVER auto-accept medium/needs_llm=True even with draft_attribution;
        # enforce V3 allowed_goals & curriculum_kind_by_id during triage hydration!
        ready_triage_strict = [
            {
                **ready_by_key["k_stat"],
                "source_key": "k_med",
                "qid": 3,
                "draft_attribution": {
                    "domain": "algebra",
                    "curriculum_nodes": ["pep:8a:14.2"],
                    "parts": [
                        {
                            "scope": "整题",
                            "goal": "calculate",
                            "model_id": "exponent_laws",
                            "secondary_models": [],
                            "solution_summary": "幂运算。",
                            "taxonomy_intents": ["exponent_notation"],
                        }
                    ],
                },
            },
            {
                **ready_by_key["k_stat"],
                "source_key": "k_bad_v3_goal",
                "qid": 4,
                "draft_attribution": {
                    "domain": "algebra",
                    "curriculum_nodes": ["pep:8a:14.2"],
                    "parts": [
                        {
                            "scope": "整题",
                            "goal": "prove",  # forbidden by scientific_notation.allowed_goals in V3!
                            "model_id": "scientific_notation",
                            "secondary_models": [],
                            "solution_summary": "科学记数法。",
                            "taxonomy_intents": ["exponent_notation"],
                        }
                    ],
                },
            },
        ]
        exp_strict = {
            3: {**exp_by_id[1], "id": 3, "source_key": "k_med"},
            4: {**exp_by_id[1], "id": 4, "source_key": "k_bad_v3_goal"},
        }
        pc_strict = {
            "k_med": {
                "confidence_band": "medium",
                "needs_llm": True,
                "has_images": False,
                "domain": "algebra",
                "curriculum_nodes": ["pep:8a:14.2"],
                "parts": [{"scope": "整题", "suggested_model_id": "polynomial_mul_div", "suggested_goal": "calculate"}],
            },
            "k_bad_v3_goal": {
                "confidence_band": "high",
                "needs_llm": False,
                "has_images": False,
                "domain": "algebra",
                "curriculum_nodes": ["pep:8a:14.2"],
                "parts": [{"scope": "整题", "suggested_model_id": "scientific_notation", "suggested_goal": "calculate"}],
            },
        }
        triage_strict = triage_attribution_with_preclassify(
            ready_answers=ready_triage_strict,
            exp_by_id=exp_strict,
            verdicts_by_key={"k_med": verdicts["k_stat"], "k_bad_v3_goal": verdicts["k_stat"]},
            valid_curriculum_ids=set(curr_info["valid_ids"]),
            preclassify_by_key=pc_strict,
            semantic_version=3,
            curriculum_kind_by_id=curr_info["kind_by_id"],
        )
        self.assertEqual(triage_strict["auto_accepted_entries"], [])
        self.assertEqual([a["source_key"] for a in triage_strict["needs_audit_answers"]], ["k_med", "k_bad_v3_goal"])
        self.assertIn("preclassify_needs_llm", triage_strict["audit_reasons_by_key"]["k_med"])
        self.assertIn("preclassify_not_high:medium", triage_strict["audit_reasons_by_key"]["k_med"])
        self.assertTrue(
            any("hydration_failed:" in r and "allowed_goals" in r for r in triage_strict["audit_reasons_by_key"]["k_bad_v3_goal"])
        )

        cls_jobs = build_classify_jobs(
            work_dir=d / "cls_audit",
            ready_answers=triage_res["needs_audit_answers"],
            exp_by_id=exp_triage,
            curriculum_info=curr_info,
            tikz_pngs_by_key={},
            preflight_by_key=pf_map,
            scoped_catalog=True,
            audit_mode=True,
            preclassify_by_key=pc_map,
            audit_reasons_by_key=triage_res["audit_reasons_by_key"],
        )
        cls_pkt = Path(cls_jobs[0].files[1]["path"]).read_text(encoding="utf-8")
        self.assertIn("missing_stem_figure", cls_pkt)
        self.assertIn("预检告警（preflight_audit）", cls_pkt)


class TestV3ClusterEdgesFormatFixAndUpgradeBank(unittest.TestCase):
    def test_v3_prototype_cluster_routing_expansion_and_anti_summary_echo_card_order(self) -> None:
        from package_edges import (
            build_edge_jobs,
            build_v3_cluster_edge_plan,
            expand_v3_cluster_decisions,
            hydrate_and_validate_edge_output,
        )

        d = _fresh_dir("v3_cluster_edges")
        docs = [
            {"id": 1, "source_key": "n1", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": "1" * 64, "asset_hashes": {}, "approved_images": []},
            {"id": 2, "source_key": "m1", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": "2" * 64, "asset_hashes": {}, "approved_images": []},
            {"id": 3, "source_key": "m2", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": "3" * 64, "asset_hashes": {}, "approved_images": []},
            {"id": 4, "source_key": "r1", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": "4" * 64, "asset_hashes": {}, "approved_images": []},
            {"id": 5, "source_key": "r2", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": "5" * 64, "asset_hashes": {}, "approved_images": []},
            {"id": 6, "source_key": "r3", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": "6" * 64, "asset_hashes": {}, "approved_images": []},
        ]
        docs_by_key = {x["source_key"]: x for x in docs}
        profiles = {
            x["source_key"]: {
                "source_key": x["source_key"],
                "status": "usable",
                "domain": "algebra",
                "curriculum_nodes": ["pep:8a:16.3"],
                "parts": [{"scope": "整题", "goal": "calculate", "model_id": "perfect_square_formula", "solution_summary": "完全平方公式变形。"}],
            }
            for x in docs
        }
        # Rust V3 Section 5.2 dict-style clusters + part_candidates!
        cand_v3 = {
            "format": "math-bank-candidates",
            "version": 2,
            "documents": docs,
            "clusters": {
                "clu_eq": {
                    "prototype_id": 2,
                    "prototype_scope": "整题",
                    "member_count": 2,
                    "members": [{"id": 2, "scope": "整题"}, {"id": 3, "scope": "整题"}],
                },
                "clu_rej": {
                    "prototype_id": 4,
                    "prototype_scope": "整题",
                    "member_count": 3,
                    "members": [{"id": 4, "scope": "整题"}, {"id": 5, "scope": "整题"}, {"id": 6, "scope": "整题"}],
                },
            },
            "sources": [
                {
                    "id": 1,
                    "source_key": "n1",
                    "part_candidates": [
                        {
                            "scope": "整题",
                            "candidates": [
                                {"id": 2, "target_scope": "整题", "cluster_id": "clu_eq", "is_prototype": True, "score": 0.92, "route": "needs_llm_judge"},
                                {"id": 3, "target_scope": "整题", "cluster_id": "clu_eq", "is_prototype": False, "score": 0.89, "route": "auto_inherit"},
                                {"id": 4, "target_scope": "整题", "cluster_id": "clu_rej", "is_prototype": True, "score": 0.60, "route": "needs_llm_judge"},
                                {"id": 5, "target_scope": "整题", "cluster_id": "clu_rej", "is_prototype": False, "score": 0.45, "route": "needs_llm_judge"},
                                {"id": 6, "target_scope": "整题", "cluster_id": "clu_rej", "is_prototype": False, "score": 0.85, "route": "needs_llm_judge"},  # high-score rescue!
                            ],
                        }
                    ],
                }
            ],
        }
        plan = build_v3_cluster_edge_plan(
            candidates_doc=cand_v3,
            selected_keys=["n1"],
            profiles_by_key=profiles,
            existing_edges=[],
        )
        # Only 2 prototype medoids (m1, r1) sent to LLM — 3 non-medoids deferred!
        self.assertEqual([(x["source_key"], x["target_key"]) for x in plan["needs_llm_judge"]], [("n1", "m1"), ("n1", "r1")])
        self.assertEqual(plan["counts"]["auto_inherit_deferred"], 3)

        qs = {x["source_key"]: {"id": x["id"], "question_type": "解答题", "pages": [{"html": f"<p>题干{x['source_key']}</p>"}]} for x in docs}
        drafts = {x["source_key"]: {"draft": {"html": f"<p>解析{x['source_key']}</p>"}} for x in docs}
        jobs = build_edge_jobs(
            work_dir=d / "edge_work",
            stage_name="edges_v3_proto",
            planned_items=plan["needs_llm_judge"],
            docs_by_key=docs_by_key,
            questions_by_key=qs,
            drafts_by_key=drafts,
            profiles_by_key=profiles,
            symmetric_v3=True,
        )
        pkt_txt = Path(jobs[0].files[1]["path"]).read_text(encoding="utf-8")
        # Anti-summary-echo order: 题干 & 解析 appear BEFORE 已有分问归属!
        self.assertLess(pkt_txt.index("- 题干："), pkt_txt.index("- 已有分问归属"))
        self.assertLess(pkt_txt.index("- 解析（分问保底"), pkt_txt.index("- 已有分问归属"))

        proto_edges = hydrate_and_validate_edge_output(
            job=jobs[0],
            parsed={
                "batch_id": jobs[0].job_id,
                "entries": [
                    {
                        "source_key": "n1",
                        "source_scope": "整题",
                        "target_key": "m1",
                        "target_scope": "整题",
                        "directed": False,
                        "tier": "equivalent",
                        "reason_zh": "两题均通过完全平方和差变形展开并合并同类项化简求值，结构完全同型。",
                        "diff_zh": "本题：系数为2和3；候选题：系数为3和5。",
                    },
                    {
                        "source_key": "n1",
                        "source_scope": "整题",
                        "target_key": "r1",
                        "target_scope": "整题",
                        "directed": False,
                        "tier": "reject",
                        "reason_zh": "一题为常规完全平方展开计算，另一题为含参配方法求最值，解题路径不同。",
                        "diff_zh": "本题：展开化简计算；候选题：配方讨论二次式最小值。",
                    },
                ],
            },
            docs_by_key=docs_by_key,
            profiles_by_key=profiles,
            judged_at="2026-12-21",
            provenance="test",
            strict_v3=True,
        )
        exp = expand_v3_cluster_decisions(
            v3_plan=plan,
            judged_prototype_edges=proto_edges,
            docs_by_key=docs_by_key,
            profiles_by_key=profiles,
            existing_edges=[],
            judged_at="2026-12-21",
            provenance="test",
        )
        # m2 inherited as equivalent; r2 pruned; r3 rescued because score 0.85 >= 0.78!
        self.assertEqual([(e["source_key"], e["target_key"], e["tier"], e["origin"]) for e in exp["inherited_edges"]], [("n1", "m2", "equivalent", "cluster_inherit")])
        self.assertEqual([x["target_key"] for x in exp["pruned_items"]], ["r2"])
        self.assertEqual([x["target_key"] for x in exp["rescue_judge_items"]], ["r3"])

        # Regression (#29 #5): symmetric proto_edge uses med_key (m1) in inferred_from/diff_zh, NOT src_k (n1);
        # cross-grade O_8b vs N_8a orients downward O_8b -> N_8a first in prompt!
        rev_proto_edge = {**proto_edges[0], "source_key": "m1", "target_key": "n1", "directed": False}
        exp_sym = expand_v3_cluster_decisions(
            v3_plan=plan,
            judged_prototype_edges=[rev_proto_edge, proto_edges[1]],
            docs_by_key=docs_by_key,
            profiles_by_key=profiles,
            existing_edges=[],
            judged_at="2026-12-21",
            provenance="test",
        )
        self.assertEqual(exp_sym["inherited_edges"][0]["inferred_from"], "cluster_equivalent_join:m1")
        self.assertIn("原型(m1)", exp_sym["inherited_edges"][0]["diff_zh"])

        cg_docs = [
            {"id": 10, "source_key": "n_8a", "domain": "geometry", "curriculum_nodes": ["pep:8a:14.2"], "content_digest": "a" * 64, "asset_hashes": {}},
            {"id": 20, "source_key": "o_8b", "domain": "geometry", "curriculum_nodes": ["pep:8b:20.1"], "content_digest": "b" * 64, "asset_hashes": {}},
        ]
        cg_profiles = {
            "n_8a": {"source_key": "n_8a", "status": "usable", "domain": "geometry", "curriculum_nodes": ["pep:8a:14.2"], "parts": [{"scope": "整题", "goal": "prove", "model_id": "triangle_congruence"}]},
            "o_8b": {"source_key": "o_8b", "status": "usable", "domain": "geometry", "curriculum_nodes": ["pep:8b:20.1"], "parts": [{"scope": "整题", "goal": "prove", "model_id": "triangle_congruence"}]},
        }
        cg_plan = build_v3_cluster_edge_plan(
            candidates_doc={
                "format": "math-bank-candidates",
                "version": 2,
                "documents": cg_docs,
                "clusters": {},
                "sources": [{"id": 20, "source_key": "o_8b", "part_candidates": [{"scope": "整题", "candidates": [{"id": 10, "target_scope": "整题", "score": 0.72, "route": "needs_llm_judge"}]}]}],
            },
            selected_keys=["n_8a"],
            profiles_by_key=cg_profiles,
            existing_edges=[],
        )
        self.assertEqual([(x["source_key"], x["target_key"]) for x in cg_plan["needs_llm_judge"]], [("o_8b", "n_8a")])

    def test_web_runner_same_session_zero_attachment_format_fix_and_drive_default(self) -> None:
        from common import digest
        from run_package_v2 import default_edge_individual_drive_urls
        from web_runner import TransportBlockedError, TransportJob, WebGeminiTransport

        self.assertTrue(
            default_edge_individual_drive_urls(
                env={"GEMINI_MCP_DRIVE_REMOTE": "gdrive:cache", "GEMINI_MCP_DRIVE_MODE": "always"}
            )
        )
        self.assertFalse(
            default_edge_individual_drive_urls(
                env={"GEMINI_MCP_DRIVE_REMOTE": "gdrive:cache", "GEMINI_MCP_DRIVE_MODE": "off"}
            )
        )

        d = _fresh_dir("format_fix_test")
        f = d / "public/q.md"
        f.parent.mkdir(parents=True)
        f.write_text("# Q", encoding="utf-8")
        job = TransportJob(
            job_id="fix_001",
            stage="classify",
            input_sha256="sha1",
            model="gemini-neon-task",
            prompt="classify",
            files=[{"path": str(f.resolve()), "sha256": digest(f)}],
        )

        run_calls: list[dict] = []

        def fake_tool(name: str, args: dict) -> dict:
            if name == "gemini_list_task_models":
                return {"models": ["gemini-neon-task"]}
            if name == "gemini_run_task":
                run_calls.append(dict(args))
                if len(run_calls) == 1:
                    return {
                        "status": "succeeded",
                        "task_id": "t_bad_json",
                        "conversation_id": "conv_abc_123",
                        "text": "这里是无效非JSON文本",
                    }
                # Second call MUST be same-session 0-attachment format_fix!
                self.assertEqual(args.get("conversation_id"), "conv_abc_123")
                self.assertFalse(args.get("files"))
                return {
                    "status": "succeeded",
                    "task_id": "t_fixed_json",
                    "conversation_id": "conv_abc_123",
                    "text": '```json\n{"entries": [{"ok": true}]}\n```',
                }
            raise AssertionError(f"Unexpected tool {name}")

        wt = WebGeminiTransport(lock_path=d / "g.lock", min_pace_seconds=0.0, tool_caller=fake_tool)
        out = wt.run_jobs([job], jobs_root=d / "jobs", allowed_roots=[d / "public"])
        self.assertEqual(out["fix_001"], {"entries": [{"ok": True}]})
        self.assertEqual(len(run_calls), 2)
        self.assertTrue((d / "jobs/classify/fix_001/raw_format_fix_1.json").is_file())

        # If format_fix returns blocked=true -> immediate exit 10 TransportBlockedError!
        d2 = _fresh_dir("format_fix_blocked")
        f2 = d2 / "public/q.md"
        f2.parent.mkdir(parents=True)
        f2.write_text("# Q", encoding="utf-8")
        job2 = TransportJob(
            job_id="fix_002",
            stage="classify",
            input_sha256="sha2",
            model="gemini-neon-task",
            prompt="classify",
            files=[{"path": str(f2.resolve()), "sha256": digest(f2)}],
        )
        call_n = 0

        def fake_tool_blk(name: str, args: dict) -> dict:
            nonlocal call_n
            if name == "gemini_list_task_models":
                return {"models": ["gemini-neon-task"]}
            if name == "gemini_run_task":
                call_n += 1
                if call_n == 1:
                    return {"status": "succeeded", "task_id": "t1", "conversation_id": "conv_9", "text": "not json"}
                return {"status": "failed", "blocked": True, "error": {"blocked": True, "message": "429"}}
            raise AssertionError(name)

        wt2 = WebGeminiTransport(lock_path=d2 / "g.lock", min_pace_seconds=0.0, tool_caller=fake_tool_blk)
        with self.assertRaises(TransportBlockedError) as ctx:
            wt2.run_jobs([job2], jobs_root=d2 / "jobs", allowed_roots=[d2 / "public"])
        self.assertEqual(ctx.exception.exit_code, 10)
        self.assertEqual(call_n, 2)

    def test_upgrade_bank_v3_migration_ws_minus_course_and_guards(self) -> None:
        from package_content import load_models_catalogue, load_valid_taxonomy_intents
        import upgrade_bank_v3 as ub3

        mig = json.loads(ub3.DEFAULT_MIGRATION_MAP_PATH.read_text(encoding="utf-8"))
        models = load_models_catalogue()
        valid_intents = load_valid_taxonomy_intents(models)

        # 1. Mega-bucket split + goal normalization + default_taxonomy_intents auto-enforcement
        mp1, notes1 = ub3.migrate_part_v2_to_v3(
            {"scope": "整题", "goal": "find_length", "model_id": "polynomial_operations", "solution_summary": "用科学记数法表示极小数。", "taxonomy_intents": []},
            profile_nodes=["pep:8a:18.4"],
            stem_text="用科学记数法表示0.000032",
            migration_map=mig,
            models=models,
            valid_intents=valid_intents,
        )
        self.assertEqual(mp1["model_id"], "scientific_notation")
        self.assertEqual(mp1["goal"], "length")
        self.assertIn("exponent_notation", mp1["taxonomy_intents"])
        self.assertTrue(any("split:polynomial_operations->scientific_notation" in n for n in notes1))

        # 2. Surgical rescue: composite_unassigned with 尺规作图 -> compass_construction
        mp2, _ = ub3.migrate_part_v2_to_v3(
            {"scope": "整题", "goal": "construct", "model_id": "composite_unassigned", "solution_summary": "尺规作角平分线。", "taxonomy_intents": []},
            profile_nodes=["pep:8a:14.3"],
            stem_text="尺规作图作角平分线",
            migration_map=mig,
            models=models,
            valid_intents=valid_intents,
        )
        self.assertEqual(mp2["model_id"], "compass_construction")
        self.assertIn("compass_draw", mp2["taxonomy_intents"])

        # 3. build_ws_minus_course removes only holdout course cleanly on real recommendation_edge_bindings FK schema,
        # clears cluster/projection_version tables, and prunes orphaned recommendation_edge_provenances (#29 #3).
        d = _fresh_dir("ws_minus_test")
        src_ws = d / "src_ws"
        src_ws.mkdir(parents=True)
        with sqlite3.connect(src_ws / "bank.sqlite3") as db:
            db.execute("CREATE TABLE questions(id INTEGER PRIMARY KEY, source_key TEXT UNIQUE, payload TEXT)")
            db.execute("CREATE TABLE retrieval_profiles(id TEXT PRIMARY KEY, payload TEXT)")
            db.execute("CREATE TABLE solution_drafts(id TEXT PRIMARY KEY, payload TEXT)")
            db.execute("CREATE TABLE workspace_meta(key TEXT PRIMARY KEY, value TEXT NOT NULL)")
            db.execute("CREATE TABLE question_clusters(cluster_id TEXT PRIMARY KEY, medoid_qid INTEGER)")
            db.execute("CREATE TABLE cluster_members(question_id INTEGER, scope TEXT, cluster_id TEXT)")
            db.execute("CREATE TABLE cluster_quotient_edges(src_cluster TEXT, dst_cluster TEXT, tier TEXT)")
            db.execute("CREATE TABLE recommendation_edge_provenances(id INTEGER PRIMARY KEY, provenance TEXT UNIQUE NOT NULL)")
            db.execute(
                "CREATE TABLE recommendation_edge_bindings(id INTEGER PRIMARY KEY, source_key TEXT NOT NULL, content_digest TEXT NOT NULL, asset_hashes TEXT NOT NULL)"
            )
            db.execute(
                "CREATE TABLE recommendation_edges(source_binding_id INTEGER NOT NULL REFERENCES recommendation_edge_bindings(id), source_scope TEXT NOT NULL, target_binding_id INTEGER NOT NULL REFERENCES recommendation_edge_bindings(id), target_scope TEXT NOT NULL, tier TEXT NOT NULL, provenance_id INTEGER NOT NULL REFERENCES recommendation_edge_provenances(id))"
            )
            db.execute("INSERT INTO questions VALUES (1, 'k_keep', ?)", (json.dumps({"course_id": "c_keep"}),))
            db.execute("INSERT INTO questions VALUES (2, 'k_drop', ?)", (json.dumps({"course_id": "g8-term1-week16"}),))
            db.execute("INSERT INTO retrieval_profiles VALUES ('k_keep', '{}'), ('k_drop', '{}')")
            db.execute("INSERT INTO solution_drafts VALUES ('k_keep', '{}'), ('k_drop', '{}')")
            db.execute("INSERT INTO workspace_meta VALUES ('projection_version', '18'), ('other_key', 'keep')")
            db.execute("INSERT INTO question_clusters VALUES ('c_dead', 2)")
            db.execute("INSERT INTO cluster_members VALUES (2, '整题', 'c_dead')")
            db.execute("INSERT INTO cluster_quotient_edges VALUES ('c_dead', 'c_dead', 'variant')")
            db.execute("INSERT INTO recommendation_edge_provenances VALUES (100, 'orphan_prov')")
            db.execute("INSERT INTO recommendation_edge_bindings VALUES (10, 'k_keep', 'a', '{}'), (20, 'k_drop', 'b', '{}')")
            db.execute("INSERT INTO recommendation_edges VALUES (10, '整题', 20, '整题', 'variant', 100)")
            db.commit()
        res_minus = ub3.build_ws_minus_course(source_ws=src_ws, dest_ws=d / "dst_ws", holdout_course_id="g8-term1-week16")
        self.assertEqual(res_minus["removed_question_count"], 1)
        self.assertEqual(res_minus["post_counts"]["table_counts"]["questions"], 1)
        self.assertEqual(res_minus["post_counts"]["table_counts"]["recommendation_edges"], 0)
        with sqlite3.connect(d / "dst_ws/bank.sqlite3") as db:
            self.assertEqual(db.execute("SELECT COUNT(*) FROM question_clusters").fetchone()[0], 0)
            self.assertEqual(db.execute("SELECT COUNT(*) FROM cluster_quotient_edges").fetchone()[0], 0)
            self.assertEqual(db.execute("SELECT COUNT(*) FROM recommendation_edge_provenances").fetchone()[0], 0)
            self.assertEqual(db.execute("SELECT COUNT(*) FROM recommendation_edge_bindings").fetchone()[0], 0)
            self.assertIsNone(db.execute("SELECT value FROM workspace_meta WHERE key='projection_version'").fetchone())
            self.assertEqual(db.execute("SELECT value FROM workspace_meta WHERE key='other_key'").fetchone()[0], "keep")
        # Source untouched
        with sqlite3.connect(src_ws / "bank.sqlite3") as db:
            self.assertEqual(db.execute("SELECT COUNT(*) FROM questions").fetchone()[0], 2)

        # 3b. delete_pair_edges_on_clone deletes BOTH conflicting reverse & old-scope edges + prunes orphan provenances (#28 #1, #29 #3).
        ws_del = d / "ws_del_clone"
        ws_del.mkdir(parents=True)
        (ws_del / ub3.CLONE_MARKER_NAME).write_text(
            json.dumps({"run_id": "r_del", "base_data_dir": str(src_ws)}),
            encoding="utf-8",
        )
        with sqlite3.connect(ws_del / "bank.sqlite3") as db:
            db.execute("CREATE TABLE recommendation_edge_provenances(id INTEGER PRIMARY KEY, provenance TEXT UNIQUE NOT NULL)")
            db.execute("CREATE TABLE recommendation_edge_bindings(id INTEGER PRIMARY KEY, source_key TEXT NOT NULL, content_digest TEXT NOT NULL, asset_hashes TEXT NOT NULL)")
            db.execute(
                "CREATE TABLE recommendation_edges("
                "source_binding_id INTEGER NOT NULL REFERENCES recommendation_edge_bindings(id), "
                "source_scope TEXT NOT NULL, "
                "target_binding_id INTEGER NOT NULL REFERENCES recommendation_edge_bindings(id), "
                "target_scope TEXT NOT NULL, "
                "tier TEXT NOT NULL, "
                "provenance_id INTEGER NOT NULL REFERENCES recommendation_edge_provenances(id))"
            )
            db.execute("INSERT INTO recommendation_edge_provenances VALUES (1, 'p_conflict'), (2, 'p_keep')")
            db.execute("INSERT INTO recommendation_edge_bindings VALUES (1, 'A', '1', '{}'), (2, 'B', '2', '{}'), (3, 'C', '3', '{}')")
            # Conflicting old-scope A->B, reverse B->A, plus unrelated A->C
            db.execute("INSERT INTO recommendation_edges VALUES (1, '整题', 2, '整题', 'variant', 1)")
            db.execute("INSERT INTO recommendation_edges VALUES (2, '第（1）问', 1, '第（1）问', 'related', 1)")
            db.execute("INSERT INTO recommendation_edges VALUES (1, '整题', 3, '整题', 'variant', 2)")
            db.commit()
        deleted_n = ub3.delete_pair_edges_on_clone(ws=ws_del, unordered_pairs={("A", "B")}, expected_run_id="r_del")
        self.assertEqual(deleted_n, 2)
        with sqlite3.connect(ws_del / "bank.sqlite3") as db:
            rem_edges = db.execute("SELECT source_binding_id, target_binding_id FROM recommendation_edges").fetchall()
            self.assertEqual(rem_edges, [(1, 3)])
            rem_provs = [r[0] for r in db.execute("SELECT id FROM recommendation_edge_provenances").fetchall()]
            self.assertEqual(rem_provs, [2])
            rem_binds = sorted(r[0] for r in db.execute("SELECT source_key FROM recommendation_edge_bindings").fetchall())
            self.assertEqual(rem_binds, ["A", "C"])

        # 4. C:-drive guard exits 2; blocked circuit-breaker exits 10 until --ack-blocked
        with self.assertRaises(ub3.UpgradeHalt) as ctx_c:
            ub3.cmd_stage_a(work_dir=Path("C:/temp/bad_v3_upgrade"))
        self.assertEqual(ctx_c.exception.exit_code, 2)

        blk_dir = _fresh_dir("upgrade_blocked_guard")
        (blk_dir / "upgrade_manifest.json").write_text(
            json.dumps(
                {
                    "run_id": "u1",
                    "tmp_dir": str(blk_dir / "tmp"),
                    "w": str(blk_dir / "w"),
                    "base_data_dir": str(blk_dir / "base"),
                    "source_snapshot": {},
                    "exe": {"resolved_path": str(blk_dir / "nope.exe"), "sha256": "0" * 64},
                    "blocked_event": {"event_id": "blk_up_99"},
                }
            ),
            encoding="utf-8",
        )
        with self.assertRaises(ub3.UpgradeHalt) as ctx_b:
            ub3.cmd_stage_b(work_dir=blk_dir, provider="replay")
        self.assertEqual(ctx_b.exception.exit_code, 10)

    def test_end_to_end_v3_edge_stages_and_upgrade_bank_stage_a_b_replay(self) -> None:
        from common import digest
        import run_package_v2 as rpv
        import upgrade_bank_v3 as ub3

        # --- Part 1: run_package_v2._run_edge_stages(v3_mode=True) full prototype -> expansion -> followup ---
        d_e = _fresh_dir("e2e_v3_edges")
        priv = d_e / "private"
        priv.mkdir(parents=True)
        w_e = d_e / "W"
        b0_e = d_e / "B0"
        w_e.mkdir()
        b0_e.mkdir()
        (priv / "baseline_edges_e0.json").write_text(json.dumps({"entries": []}), encoding="utf-8")

        docs = [
            {"id": 1, "source_key": "n1", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": "1" * 64, "asset_hashes": {}, "approved_images": []},
            {"id": 2, "source_key": "m1", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": "2" * 64, "asset_hashes": {}, "approved_images": []},
            {"id": 3, "source_key": "m2", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": "3" * 64, "asset_hashes": {}, "approved_images": []},
            {"id": 4, "source_key": "r1", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": "4" * 64, "asset_hashes": {}, "approved_images": []},
            {"id": 5, "source_key": "r2", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": "5" * 64, "asset_hashes": {}, "approved_images": []},
        ]
        cand_v3 = {
            "format": "math-bank-candidates",
            "version": 2,
            "documents": docs,
            "clusters": {
                "c1": {"prototype_id": 2, "prototype_scope": "整题", "member_count": 2, "members": [{"id": 2, "scope": "整题"}, {"id": 3, "scope": "整题"}]},
                "c2": {"prototype_id": 4, "prototype_scope": "整题", "member_count": 2, "members": [{"id": 4, "scope": "整题"}, {"id": 5, "scope": "整题"}]},
            },
            "sources": [
                {
                    "id": 1,
                    "source_key": "n1",
                    "part_candidates": [
                        {
                            "scope": "整题",
                            "candidates": [
                                {"id": 2, "target_scope": "整题", "cluster_id": "c1", "is_prototype": True, "score": 0.91, "route": "needs_llm_judge"},
                                {"id": 3, "target_scope": "整题", "cluster_id": "c1", "is_prototype": False, "score": 0.88, "route": "auto_inherit"},
                                {"id": 4, "target_scope": "整题", "cluster_id": "c2", "is_prototype": True, "score": 0.55, "route": "needs_llm_judge"},
                                {"id": 5, "target_scope": "整题", "cluster_id": "c2", "is_prototype": False, "score": 0.83, "route": "needs_llm_judge"},
                            ],
                        }
                    ],
                }
            ],
        }
        ws_state = {
            "questions_by_key": {x["source_key"]: {"id": x["id"], "question_type": "解答题", "pages": [{"html": f"<p>{x['source_key']}</p>"}]} for x in docs},
            "drafts_by_key": {x["source_key"]: {"draft": {"html": "<p>解：略.</p>"}} for x in docs},
            "profiles_by_key": {
                x["source_key"]: {
                    "state": "usable",
                    "profile": {
                        "source_key": x["source_key"],
                        "domain": "algebra",
                        "curriculum_nodes": ["pep:8a:16.3"],
                        "parts": [{"scope": "整题", "goal": "calculate", "model_id": "perfect_square_formula", "secondary_models": [], "solution_summary": "完全平方公式变形。"}],
                    },
                }
                for x in docs
            },
        }
        manifest_e = {
            "run_id": "run_v3_e1",
            "mode": "package",
            "top_k": 12,
            "selected_keys": ["n1"],
            "changed_evidence_keys": ["n1"],
            "existing_changed_evidence_keys": [],
            "b0_bank_sha256": "0" * 64,
            "baseline_edge_count": 0,
            "stages": {},
        }
        executed_stages: list[tuple[str, int]] = []

        def fake_exec_v3(*, jobs, validate_parsed=None, **kwargs):
            out = {}
            for job in jobs:
                executed_stages.append((job.stage, len(job.metadata["expected_pairs"])))
                entries = []
                for sk, tk in job.metadata["expected_pairs"]:
                    if tk == "m1":
                        tier, rz = "equivalent", "两题均用完全平方和差公式直接展开合并同类项化简，结构完全一致。"
                    elif tk == "r1":
                        tier, rz = "reject", "一题为常规展开化简，另一题为含参配方求极值，解法核心路径不同。"
                    else:
                        tier, rz = "variant", "两题均采用完全平方公式整体代换变形化简求值，系数与符号构成变式。"
                    entries.append(
                        {
                            "source_key": sk,
                            "source_scope": "整题",
                            "target_key": tk,
                            "target_scope": "整题",
                            "directed": False,
                            "tier": tier,
                            "reason_zh": rz,
                            "diff_zh": f"本题：{sk}给常规系数；候选题：{tk}改变系数与问法结构。",
                        }
                    )
                parsed = {"batch_id": job.job_id, "entries": entries}
                if validate_parsed is not None:
                    validate_parsed(job, parsed)
                out[job.job_id] = parsed
            return out

        with patch.object(rpv, "detect_v3_cli_capabilities", return_value={"preclassify": True, "audit_graph": True, "cluster_aware_candidates": True}), \
             patch.object(rpv, "run_candidates_v3", return_value=cand_v3), \
             patch.object(rpv, "read_all_questions_and_enrichment", return_value=ws_state), \
             patch.object(rpv, "_execute_jobs", side_effect=fake_exec_v3):
            rpv._run_edge_stages(
                batch_dir=d_e,
                manifest=manifest_e,
                w=w_e,
                b0=b0_e,
                exe=d_e / "fake.exe",
                tmp_dir=d_e / "tmp",
                provider="replay",
                replay_dir=d_e / "rep",
                model="gemini-neon-task",
                until_stage="JUDGE_REMAINING",
                tool_caller=None,
                gemini_lock_path=d_e / "g.lock",
                judged_at="2026-12-21",
                v3_mode=True,
            )
        # Prototype wave judged 2 medoids (m1, r1); followup wave rescued 1 high-score member (r2); m2 inherited!
        self.assertEqual(executed_stages, [("edges_v3_proto", 2), ("edges_v3_followup", 1)])
        self.assertEqual(manifest_e["stages"]["mirror"]["inherited"], 1)
        self.assertEqual(manifest_e["stages"]["mirror"]["rescue"], 1)
        self.assertEqual(manifest_e["stages"]["judge_remaining"]["total_web_edge_jobs"], 2)

        # --- Part 2: upgrade_bank_v3 Stage A + Stage B replay end-to-end ---
        d_u = _fresh_dir("e2e_upgrade_v3")
        base_ws = d_u / "base_ws"
        base_ws.mkdir(parents=True)
        hist_db = d_u / "hist.sqlite3"
        fake_exe = d_u / "fake_feichang.exe"
        fake_exe.write_bytes(b"fake-exe-bytes")
        exe_info = {"resolved_path": str(fake_exe), "sha256": digest(fake_exe), "stale_against_sources": False}

        def _seed_db(db_path: Path, *, nr_q3: bool) -> None:
            with sqlite3.connect(db_path) as db:
                db.execute("CREATE TABLE questions(id INTEGER PRIMARY KEY, source_key TEXT UNIQUE, payload TEXT)")
                db.execute("CREATE TABLE retrieval_profiles(id TEXT PRIMARY KEY, payload TEXT)")
                db.execute("CREATE TABLE solution_drafts(id TEXT PRIMARY KEY, payload TEXT)")
                db.execute("CREATE TABLE curriculum_nodes(id TEXT PRIMARY KEY, payload TEXT)")
                db.execute("CREATE TABLE recommendation_edges(id INTEGER PRIMARY KEY, payload TEXT)")
                db.execute("CREATE TABLE question_curriculum(question_id INTEGER, node_id TEXT)")
                for nid, vol, title in (
                    ("pep:8a:18.4", "8a", "整数指数幂"),
                    ("pep:8a:14.2", "8a", "三角形全等的判定"),
                    ("pep:8b:20.1", "8b", "勾股定理"),
                ):
                    db.execute("INSERT INTO curriculum_nodes VALUES (?, ?)", (nid, json.dumps({"id": nid, "kind": "section", "volume": vol, "code": nid.split(":")[-1], "title": title})))
                q_rows = [
                    (1, "k1", {"course_id": "c1", "question_type": "填空题", "chapter": "18", "lesson": "18.4", "pages": [{"html": '<p>某芯片的最小线宽为 0.00012 米，用科学记数法表示 0.00012 为 <span class="blank"></span>.</p>'}]}),
                    (2, "k2", {"course_id": "c1", "question_type": "解答题", "chapter": "14", "lesson": "14.2", "pages": [{"html": "<p>已知三角形两条边及夹角相等，求证对应线段相等并写出推导步骤。</p>"}]}),
                    (3, "k3", {"course_id": "c1", "question_type": "解答题", "chapter": "20", "lesson": "20.1", "pages": [{"html": "<p>在直角三角形中已知两直角边分别为 3 和 4，用勾股定理求斜边长。</p>"}]}),
                ]
                for qid, sk, qp in q_rows:
                    db.execute("INSERT INTO questions VALUES (?, ?, ?)", (qid, sk, json.dumps(qp, ensure_ascii=False)))
                    db.execute("INSERT INTO solution_drafts VALUES (?, ?)", (sk, json.dumps({"state": "pending", "draft": {"html": "<div class='answer-solution'><p>解：略.</p></div>", "origin": "no_reference_solve", "verification": "self_checked"}})))
                p_rows = [
                    ("k1", {"state": "usable", "profile": {"source_key": "k1", "content_digest": "1" * 64, "status": "usable", "domain": "algebra", "curriculum_nodes": ["pep:8a:18.4"], "parts": [{"scope": "整题", "goal": "calculate", "model_id": "polynomial_operations", "secondary_models": [], "solution_summary": "科学记数法转换。", "taxonomy_intents": []}], "reasons": []}}),
                    ("k2", {"state": "usable", "profile": {"source_key": "k2", "content_digest": "2" * 64, "status": "usable", "domain": "mixed", "curriculum_nodes": ["pep:8a:14.2"], "parts": [{"scope": "整题", "goal": "prove", "model_id": "composite_unassigned", "secondary_models": [], "solution_summary": "待定综合题。", "taxonomy_intents": []}], "reasons": []}}),
                    ("k3", {"state": "needs_review" if nr_q3 else "usable", "profile": {"source_key": "k3", "content_digest": "3" * 64, "status": "needs_review" if nr_q3 else "usable", "domain": "geometry", "curriculum_nodes": ["pep:8b:20.1"], "parts": [{"scope": "整题", "goal": "find_length", "model_id": "pythagoras_application", "secondary_models": [], "solution_summary": "勾股定理求长。", "taxonomy_intents": []}], "reasons": ["stem_defect_missing_len"] if nr_q3 else []}}),
                ]
                for sk, pp in p_rows:
                    db.execute("INSERT INTO retrieval_profiles VALUES (?, ?)", (sk, json.dumps(pp, ensure_ascii=False)))
                db.execute("INSERT INTO question_curriculum VALUES (1, 'pep:8a:18.4'), (2, 'pep:8a:14.2'), (3, 'pep:8b:20.1')")
                db.commit()

        _seed_db(base_ws / "bank.sqlite3", nr_q3=False)
        _seed_db(hist_db, nr_q3=True)
        base_sha_before = digest(base_ws / "bank.sqlite3")

        exported_entries = [
            {"id": 1, "source_key": "k1", "expected_revision": 1, "profile_revision": 1, "content_digest": "1" * 64, "asset_hashes": {}, "answer_digest": "a" * 64, "source_semantic_text": "某芯片的最小线宽为 0.00012 米，用科学记数法表示 0.00012 为 ____.", "pages": [{"html": '<p>某芯片的最小线宽为 0.00012 米，用科学记数法表示 0.00012 为 <span class="blank"></span>.</p>'}]},
            {"id": 2, "source_key": "k2", "expected_revision": 1, "profile_revision": 1, "content_digest": "2" * 64, "asset_hashes": {}, "answer_digest": "b" * 64, "source_semantic_text": "已知三角形两条边及夹角相等，求证对应线段相等并写出推导步骤。", "pages": [{"html": "<p>已知三角形两条边及夹角相等，求证对应线段相等并写出推导步骤。</p>"}]},
            {"id": 3, "source_key": "k3", "expected_revision": 1, "profile_revision": 1, "content_digest": "3" * 64, "asset_hashes": {}, "answer_digest": "c" * 64, "source_semantic_text": "在直角三角形中已知两直角边分别为 3 和 4，用勾股定理求斜边长。", "pages": [{"html": "<p>在直角三角形中已知两直角边分别为 3 和 4，用勾股定理求斜边长。</p>"}]},
        ]
        # 1 stale edge (purged), 1 mutual mismatch pair k1<->k2 (queued for Stage B rejudge)
        baseline_edges = [
            {"source_key": "k1", "source_scope": "整题", "target_key": "k3", "target_scope": "整题", "tier": "variant", "reason_zh": "旧失效边。", "diff_zh": "本题：旧；候选题：旧。", "source_digest": "f" * 64, "source_asset_hashes": {}, "target_digest": "3" * 64, "target_asset_hashes": {}, "judged_at": "2026-12-01", "provenance": "old"},
            {"source_key": "k1", "source_scope": "整题", "target_key": "k2", "target_scope": "整题", "tier": "related", "reason_zh": "两题存在局部前置关联但目标不同，暂作拓展参考。", "diff_zh": "本题：科学记数法；候选题：几何推导。", "source_digest": "1" * 64, "source_asset_hashes": {}, "target_digest": "2" * 64, "target_asset_hashes": {}, "judged_at": "2026-12-10", "provenance": "old"},
            {"source_key": "k2", "source_scope": "整题", "target_key": "k1", "target_scope": "整题", "tier": "reject", "reason_zh": "两题考查领域与解题构造完全不同，不可直接互推练习。", "diff_zh": "本题：几何推导；候选题：科学记数法。", "source_digest": "2" * 64, "source_asset_hashes": {}, "target_digest": "1" * 64, "target_asset_hashes": {}, "judged_at": "2026-12-10", "provenance": "old"},
        ]

        def fake_export_q(*, ws, ids, dest, exe, tmp_dir, **kwargs):
            doc = {"format": "math-bank-retrieval-input", "version": 1, "entries": exported_entries}
            Path(dest).write_text(json.dumps(doc, ensure_ascii=False), encoding="utf-8")
            return doc

        def fake_export_e(*, ws, dest, exe, tmp_dir):
            doc = {"format": "math-bank-edges", "version": 1, "entries": baseline_edges}
            Path(dest).write_text(json.dumps(doc, ensure_ascii=False), encoding="utf-8")
            by_k = {(e["source_key"], e["source_scope"], e["target_key"], e["target_scope"]): e for e in baseline_edges}
            return baseline_edges, by_k

        work_u = d_u / "work_u"
        with patch.object(ub3, "resolve_exe", return_value=exe_info), \
             patch.object(ub3, "detect_v3_cli_capabilities", return_value={"preclassify": False, "audit_graph": False, "cluster_aware_candidates": False}), \
             patch.object(ub3, "ensure_clone_projection_current", return_value=False), \
             patch.object(ub3, "probe_exe_capabilities", return_value={"edges_validate_ok": True}), \
             patch.object(ub3, "export_questions_chunked", side_effect=fake_export_q), \
             patch.object(ub3, "export_edges_map", side_effect=fake_export_e):
            m_a = ub3.cmd_stage_a(
                work_dir=work_u,
                base_data_dir=base_ws,
                historical_db_path=hist_db,
                blind_sample_size=2,
            )

        self.assertEqual(m_a["state"], "STAGE_A_DONE")
        q_counts = m_a["stage_a"]["queue_counts"]
        self.assertEqual(q_counts["restored_historical_needs_review"], 1)  # k3 restored automatically!
        self.assertEqual(q_counts["purged_edges"], 1)  # stale k1->k3 purged!
        self.assertEqual(q_counts["attribution_audit"], 1)  # k2 composite_unassigned queued!
        self.assertEqual(q_counts["edge_rejudge"], 1)  # k1<->k2 mutual mismatch queued!

        migrated = json.loads((work_u / "stage_a/migrated_profiles_v3.json").read_text(encoding="utf-8"))
        by_sk = {e["source_key"]: e for e in migrated["entries"]}
        self.assertEqual(by_sk["k1"]["parts"][0]["model_id"], "scientific_notation")
        self.assertEqual(by_sk["k3"]["status"], "needs_review")
        self.assertEqual(by_sk["k3"]["parts"][0]["goal"], "length")

        # Stage B replay on work_u (with mocked edge import verification)
        rep_dir = d_u / "stage_b_replay"
        (rep_dir / "classify").mkdir(parents=True)
        (rep_dir / "upgrade_edges_b").mkdir(parents=True)
        (rep_dir / "classify/cls_001.json").write_text(
            json.dumps(
                {
                    "batch_id": "cls_001",
                    "entries": [
                        {
                            "qid": 2,
                            "source_key": "k2",
                            "domain": "geometry",
                            "curriculum_nodes": ["pep:8a:14.2"],
                            "status": "usable",
                            "reasons": [],
                            "parts": [
                                {
                                    "scope": "整题",
                                    "goal": "prove",
                                    "model_id": "triangle_congruence",
                                    "secondary_models": [],
                                    "solution_summary": "由全等判定证线段相等。",
                                    "anchors": [],
                                    "taxonomy_intents": ["congruence_test"],
                                }
                            ],
                        }
                    ],
                },
                ensure_ascii=False,
            ),
            encoding="utf-8",
        )
        (rep_dir / "upgrade_edges_b/upgrade_edges_b_001_text.json").write_text(
            json.dumps(
                {
                    "batch_id": "upgrade_edges_b_001_text",
                    "entries": [
                        {
                            "source_key": "k1",
                            "source_scope": "整题",
                            "target_key": "k2",
                            "target_scope": "整题",
                            "directed": False,
                            "tier": "reject",
                            "reason_zh": "一题为代数科学记数法转换，另一题为几何三角形全等证明，跨领域无配练关联。",
                            "diff_zh": "本题：代数小数科学记数法表示；候选题：几何全等三角形证明。",
                        }
                    ],
                },
                ensure_ascii=False,
            ),
            encoding="utf-8",
        )
        with patch.object(ub3, "export_edges_map", side_effect=fake_export_e), \
             patch.object(ub3, "import_edges_twice_and_verify", return_value={"delta_count": 1, "roundtrip_verified": True}):
            m_b = ub3.cmd_stage_b(
                work_dir=work_u,
                provider="replay",
                replay_dir=rep_dir,
                judged_at="2026-12-21",
                skip_blind_audit=True,
            )
        self.assertEqual(m_b["state"], "STAGE_B_DONE")
        self.assertEqual(m_b["stage_b"]["attribution_audited_count"], 1)
        self.assertEqual(m_b["stage_b"]["rejudged_edge_count"], 1)
        # Protected base DB strictly untouched!
        self.assertEqual(digest(base_ws / "bank.sqlite3"), base_sha_before)

    def test_stage_b_live_profile_revision_demotion_handoff_old_reasons_and_blind_dual_metrics(self) -> None:
        """Regression test covering #28 #1/#2/#3 and #29 #1/#5 end-to-end in cmd_stage_b."""
        from common import digest
        import upgrade_bank_v3 as ub3

        d = _fresh_dir("stage_b_handoff_reg")
        w = d / "W"
        base_ws = d / "base"
        w.mkdir(parents=True)
        base_ws.mkdir(parents=True)
        (base_ws / "bank.sqlite3").write_bytes(b"immutable-base")
        fake_exe = d / "feichang.exe"
        fake_exe.write_bytes(b"v3-exe")
        (w / ub3.CLONE_MARKER_NAME).write_text(
            json.dumps({"run_id": "run_sb", "base_data_dir": str(base_ws)}),
            encoding="utf-8",
        )
        with sqlite3.connect(w / "bank.sqlite3") as db:
            db.execute("CREATE TABLE questions(id INTEGER PRIMARY KEY, source_key TEXT UNIQUE, payload TEXT)")
            db.execute("CREATE TABLE retrieval_profiles(id TEXT PRIMARY KEY, payload TEXT)")
            db.execute("CREATE TABLE solution_drafts(id TEXT PRIMARY KEY, payload TEXT)")
            db.execute("CREATE TABLE curriculum_nodes(id TEXT PRIMARY KEY, payload TEXT)")
            db.execute("CREATE TABLE recommendation_edge_provenances(id INTEGER PRIMARY KEY, provenance TEXT UNIQUE NOT NULL)")
            db.execute("CREATE TABLE recommendation_edge_bindings(id INTEGER PRIMARY KEY, source_key TEXT NOT NULL, content_digest TEXT NOT NULL, asset_hashes TEXT NOT NULL)")
            db.execute(
                "CREATE TABLE recommendation_edges("
                "source_binding_id INTEGER NOT NULL REFERENCES recommendation_edge_bindings(id), "
                "source_scope TEXT NOT NULL, "
                "target_binding_id INTEGER NOT NULL REFERENCES recommendation_edge_bindings(id), "
                "target_scope TEXT NOT NULL, "
                "tier TEXT NOT NULL, "
                "provenance_id INTEGER NOT NULL REFERENCES recommendation_edge_provenances(id))"
            )
            db.execute("INSERT INTO curriculum_nodes VALUES ('pep:8a:14.2', ?)", (json.dumps({"id": "pep:8a:14.2", "kind": "section", "volume": "8a", "code": "14.2", "title": "全等"}),))
            for qid, sk in ((1, "k_ok"), (2, "k_demote"), (3, "k_ok2")):
                db.execute("INSERT INTO questions VALUES (?, ?, ?)", (qid, sk, json.dumps({"course_id": "c1", "question_type": "解答题", "chapter": "14", "lesson": "14.2", "pages": [{"html": f"<p>题目{sk}求证全等。</p>"}]})))
                db.execute("INSERT INTO solution_drafts VALUES (?, ?)", (sk, json.dumps({"state": "pending", "draft": {"html": "<div class='answer-solution'><p>解：略.</p></div>", "origin": "no_reference_solve", "verification": "self_checked"}})))
                db.execute("INSERT INTO retrieval_profiles VALUES (?, ?)", (sk, json.dumps({"state": "usable", "profile": {"source_key": sk, "status": "usable", "domain": "geometry", "curriculum_nodes": ["pep:8a:14.2"], "parts": [{"scope": "整题", "goal": "prove", "model_id": "triangle_congruence", "secondary_models": [], "solution_summary": "全等证明。", "taxonomy_intents": ["congruence_test"]}]}})))
            db.execute("INSERT INTO recommendation_edge_provenances VALUES (1, 'p_demote'), (2, 'p_pair')")
            db.execute("INSERT INTO recommendation_edge_bindings VALUES (1, 'k_ok', ?, '{}'), (2, 'k_demote', ?, '{}'), (3, 'k_ok2', ?, '{}')", ("1" * 64, "2" * 64, "3" * 64))
            # Edge touching k_demote (must be purged after B1 demotion!) + reverse edge k_ok2->k_ok (must be deleted before B2 patch!)
            db.execute("INSERT INTO recommendation_edges VALUES (1, '整题', 2, '整题', 'variant', 1)")
            db.execute("INSERT INTO recommendation_edges VALUES (3, '整题', 1, '整题', 'related', 2)")
            db.commit()

        stage_a = d / "stage_a"
        stage_a.mkdir(parents=True)
        # Stale Stage A export has profile_revision=1; live W has profile_revision=2!
        stale_exp = {
            "entries": [
                {"id": 1, "source_key": "k_ok", "expected_revision": 1, "profile_revision": 1, "content_digest": "1" * 64, "asset_hashes": {}, "answer_digest": "a" * 64, "pages": [{"html": "<p>题目k_ok求证全等。</p>"}]},
                {"id": 2, "source_key": "k_demote", "expected_revision": 1, "profile_revision": 1, "content_digest": "2" * 64, "asset_hashes": {}, "answer_digest": "b" * 64, "pages": [{"html": "<p>题目k_demote求证全等。</p>"}]},
                {"id": 3, "source_key": "k_ok2", "expected_revision": 1, "profile_revision": 1, "content_digest": "3" * 64, "asset_hashes": {}, "answer_digest": "c" * 64, "pages": [{"html": "<p>题目k_ok2求证全等。</p>"}]},
            ]
        }
        (stage_a / "all_exported_questions.json").write_text(json.dumps(stale_exp), encoding="utf-8")
        (stage_a / "migrated_profiles_v3.json").write_text(
            json.dumps(
                {
                    "entries": [
                        {"source_key": sk, "status": "usable", "domain": "geometry", "curriculum_nodes": ["pep:8a:14.2"], "parts": [{"scope": "整题", "goal": "prove", "model_id": "triangle_congruence", "secondary_models": [], "solution_summary": "全等。", "taxonomy_intents": ["congruence_test"]}], "solution_draft": {"html": "<div class='answer-solution'><p>解：略.</p></div>", "origin": "no_reference_solve", "verification": "self_checked"}}
                        for sk in ("k_ok", "k_demote", "k_ok2")
                    ]
                }
            ),
            encoding="utf-8",
        )
        (stage_a / "preflight_audit_full.json").write_text(json.dumps({"items": []}), encoding="utf-8")
        (stage_a / "clean_edges_stage_a.json").write_text(
            json.dumps(
                {
                    "entries": [
                        {"source_key": "k_ok", "source_scope": "整题", "target_key": "k_demote", "target_scope": "整题", "tier": "variant", "reason_zh": "旧边。", "diff_zh": "本题：旧；候选题：旧。", "source_digest": "1" * 64, "source_asset_hashes": {}, "target_digest": "2" * 64, "target_asset_hashes": {}, "judged_at": "2026-12-01", "provenance": "old"},
                        {"source_key": "k_ok2", "source_scope": "整题", "target_key": "k_ok", "target_scope": "整题", "tier": "related", "reason_zh": "旧反向边。", "diff_zh": "本题：旧；候选题：旧。", "source_digest": "3" * 64, "source_asset_hashes": {}, "target_digest": "1" * 64, "target_asset_hashes": {}, "judged_at": "2026-12-01", "provenance": "old"},
                    ]
                }
            ),
            encoding="utf-8",
        )
        (stage_a / "surgical_queues.json").write_text(
            json.dumps(
                {
                    "attribution_audit_queue": [
                        {"source_key": "k_demote", "qid": 2, "reason_codes": ["historical_needs_review_verify_fix"]}
                    ],
                    "edge_rejudge_queue": [
                        {"source_key": "k_ok", "source_scope": "整题", "target_key": "k_demote", "target_scope": "整题", "reason_codes": ["test_drop"]},
                        {"source_key": "k_ok", "source_scope": "整题", "target_key": "k_ok2", "target_scope": "整题", "reason_codes": ["mutual_tier_mismatch"]},
                    ],
                    "blind_audit_sample": {
                        "edge_items": [
                            {"source_key": "k_ok", "source_scope": "整题", "target_key": "k_demote", "target_scope": "整题", "expected_tier": "variant"},
                            {"source_key": "k_ok", "source_scope": "整题", "target_key": "k_ok2", "target_scope": "整题", "expected_tier": "related"},
                        ]
                    },
                }
            ),
            encoding="utf-8",
        )
        triage_dir = d / "triage"
        triage_dir.mkdir()
        (triage_dir / "triage_88_needs_review.json").write_text(
            json.dumps(
                {
                    "verify_fix_via_web": [
                        {"qid": 2, "source_key": "k_demote", "old_reasons": ["源题定量矛盾：AB=6时最大面积9小于18"]}
                    ]
                },
                ensure_ascii=False,
            ),
            encoding="utf-8",
        )
        (d / "upgrade_manifest.json").write_text(
            json.dumps(
                {
                    "run_id": "run_sb",
                    "tmp_dir": str(d / "tmp"),
                    "w": str(w),
                    "base_data_dir": str(base_ws),
                    "source_snapshot": {"files": {}},
                    "exe": {"resolved_path": str(fake_exe), "sha256": digest(fake_exe)},
                    "v3_capabilities": {"preclassify": True, "audit_graph": False, "cluster_aware_candidates": True},
                    "blocked_event": None,
                    "stage_a": {},
                    "stage_b": {},
                }
            ),
            encoding="utf-8",
        )
        rep_dir = d / "replay"
        (rep_dir / "classify").mkdir(parents=True)
        (rep_dir / "upgrade_edges_b").mkdir(parents=True)
        (rep_dir / "upgrade_blind_audit").mkdir(parents=True)
        (rep_dir / "classify/cls_001.json").write_text(
            json.dumps(
                {
                    "batch_id": "cls_001",
                    "entries": [
                        {
                            "qid": 2,
                            "source_key": "k_demote",
                            "domain": "geometry",
                            "curriculum_nodes": ["pep:8a:14.2"],
                            "status": "needs_review",
                            "reasons": ["源题定量矛盾未修复"],
                            "parts": [
                                {
                                    "scope": "整题",
                                    "goal": "prove",
                                    "model_id": "triangle_congruence",
                                    "secondary_models": [],
                                    "solution_summary": "原题定量矛盾待人工修订。",
                                    "anchors": [],
                                    "taxonomy_intents": ["congruence_test"],
                                }
                            ],
                        }
                    ],
                },
                ensure_ascii=False,
            ),
            encoding="utf-8",
        )
        edge_resp = {
            "entries": [
                {
                    "source_key": "k_ok",
                    "source_scope": "整题",
                    "target_key": "k_ok2",
                    "target_scope": "整题",
                    "directed": False,
                    "tier": "variant",
                    "reason_zh": "两题均采用三角形全等SAS判定推导对应线段相等，结构同型变式。",
                    "diff_zh": "本题：给等边条件；候选题：改给角平分线条件。",
                }
            ]
        }
        (rep_dir / "upgrade_edges_b/upgrade_edges_b_001_text.json").write_text(
            json.dumps({"batch_id": "upgrade_edges_b_001_text", **edge_resp}, ensure_ascii=False), encoding="utf-8"
        )
        (rep_dir / "upgrade_blind_audit/upgrade_blind_audit_001_text.json").write_text(
            json.dumps({"batch_id": "upgrade_blind_audit_001_text", **edge_resp}, ensure_ascii=False), encoding="utf-8"
        )

        def fake_live_export(*, ws, ids, dest, exe, tmp_dir, **kwargs):
            # Simulates live W returning profile_revision=2 (post-Stage-A)!
            ents = [{**e, "profile_revision": 2} for e in stale_exp["entries"] if e["id"] in set(ids)]
            doc = {"format": "math-bank-retrieval-input", "version": 1, "entries": ents}
            Path(dest).write_text(json.dumps(doc), encoding="utf-8")
            return doc

        with patch.object(ub3, "verify_source_unchanged", return_value=None), \
             patch.object(ub3, "export_questions_chunked", side_effect=fake_live_export), \
             patch.object(ub3, "strict_validate_sidecar", return_value={"valid": True, "entries": 1}), \
             patch.object(ub3, "import_profiles_twice", return_value=[{"applied": 1, "unchanged": 0}, {"applied": 0, "unchanged": 1}]), \
             patch.object(ub3, "export_edges_map", return_value=([], {})), \
             patch.object(ub3, "import_edges_twice_and_verify", return_value={"delta_count": 1, "roundtrip_verified": True}):
            res_b = ub3.cmd_stage_b(
                work_dir=d,
                provider="replay",
                replay_dir=rep_dir,
                judged_at="2026-12-21",
                skip_blind_audit=False,
                triage_dir=triage_dir,
            )

        sb = res_b["stage_b"]
        # 1. Live profile_revision=2 stamped onto audited_profiles_patch.json (#29 #1)
        audited = json.loads((d / "stage_b/audited_profiles_patch.json").read_text(encoding="utf-8"))
        self.assertEqual(audited["entries"][0]["profile_revision"], 2)
        # 2. old_reasons defect text injected into Stage B1 classify packet (#28 #3)
        pkt_txt = (d / "public/classify/cls_001_packet.md").read_text(encoding="utf-8")
        self.assertIn("historical_defect_to_verify:源题定量矛盾：AB=6时最大面积9小于18", pkt_txt)
        # 3. Demoted k_demote purged on W + filtered out of edge_queue, blind_items, and upgraded_edges_full (#28 #2)
        self.assertEqual(sb["b1_newly_non_usable_keys"], ["k_demote"])
        self.assertEqual(sb["b1_non_usable_purge"]["stale_edges_deleted"], 1)
        self.assertEqual(sb["dropped_non_usable_edge_pairs"], 1)
        self.assertEqual(sb["dropped_non_usable_blind_pairs"], 1)
        # 4. Conflicting reverse k_ok2->k_ok deleted on W before B2 edge patch (#28 #1)
        self.assertEqual(sb["deleted_conflicting_prior_edges"], 1)
        with sqlite3.connect(w / "bank.sqlite3") as db:
            self.assertEqual(db.execute("SELECT COUNT(*) FROM recommendation_edges").fetchone()[0], 0)
            self.assertEqual(db.execute("SELECT COUNT(*) FROM recommendation_edge_provenances").fetchone()[0], 0)
        # 5. Dual blind-audit metrics (vs_pre_stage_b=0.0 vs vs_post_stage_b=1.0) (#29 #5)
        self.assertEqual(sb["blind_audit"]["vs_pre_stage_b"]["exact_tier_agreement"], 0.0)
        self.assertEqual(sb["blind_audit"]["vs_post_stage_b"]["exact_tier_agreement"], 1.0)
        self.assertEqual(sb["blind_audit"]["pairs_changed_in_stage_b"], 1)

    def test_batch_error_aggregation_and_scoped_catalog_allowed_goals_flag(self) -> None:
        """Regression test covering #46: batch-wide error aggregation (classify + edges) & catalog goals flag."""
        from package_content import (
            hydrate_and_validate_classification,
            render_scoped_classify_catalog_text,
        )
        from package_edges import hydrate_and_validate_edge_output
        from web_runner import TransportJob

        # 1. render_scoped_classify_catalog_text includes compact goals=[...] by default and omits when False
        curr_info = {
            "nodes_sha256": "0" * 64,
            "hierarchy": [{"id": "pep:8a:16.1", "volume": "8a", "kind": "section", "path_zh": "幂的运算"}],
        }
        cat_with_goals = render_scoped_classify_catalog_text(curriculum_info=curr_info, scoped=True, include_allowed_goals=True)
        cat_without_goals = render_scoped_classify_catalog_text(curriculum_info=curr_info, scoped=True, include_allowed_goals=False)
        self.assertIn("| goals=[", cat_with_goals)
        self.assertNotIn("| goals=[", cat_without_goals)

        # 2. hydrate_and_validate_classification aggregates ALL 3 separate errors across 3 entries in one ValueError!
        exp_by_id = {
            1: {"id": 1, "source_key": "q1", "expected_revision": 1, "profile_revision": 1, "content_digest": "1" * 64, "asset_hashes": {}, "answer_digest": "a" * 64, "pages": [{"html": "<p>单问题计算。</p>"}]},
            2: {"id": 2, "source_key": "q2", "expected_revision": 1, "profile_revision": 1, "content_digest": "2" * 64, "asset_hashes": {}, "answer_digest": "b" * 64, "pages": [{"html": "<p>幂运算求值。</p>"}]},
            3: {"id": 3, "source_key": "q3", "expected_revision": 1, "profile_revision": 1, "content_digest": "3" * 64, "asset_hashes": {}, "answer_digest": "c" * 64, "pages": [{"html": "<p>科学记数法。</p>"}]},
        }
        ready_by_key = {
            f"q{i}": {"qid": i, "source_key": f"q{i}", "answer_html": "<p>1</p>"}
            for i in (1, 2, 3)
        }
        verdicts = {
            f"q{i}": {"origin": "no_reference_solve", "verification": "self_checked", "max_status": "usable", "reasons": [], "provenance_summary": "test"}
            for i in (1, 2, 3)
        }
        raw_bad_cls = [
            {
                "qid": 1,
                "source_key": "q1",
                "domain": "algebra",
                "curriculum_nodes": ["pep:8a:16.1"],
                "status": "usable",
                "reasons": [],
                "parts": [{"scope": "第（2）问", "goal": "calculate", "model_id": "exponent_laws", "secondary_models": [], "solution_summary": "幂运算。", "anchors": [], "taxonomy_intents": []}],
            },
            {
                "qid": 2,
                "source_key": "q2",
                "domain": "algebra",
                "curriculum_nodes": ["pep:8a:16.1"],
                "status": "usable",
                "reasons": [],
                "parts": [{"scope": "整题", "goal": "prove", "model_id": "scientific_notation", "secondary_models": [], "solution_summary": "科学记数法。", "anchors": [], "taxonomy_intents": []}],
            },
            {
                "qid": 3,
                "source_key": "q3",
                "domain": "algebra",
                "curriculum_nodes": ["pep:8a:16.1"],
                "status": "usable",
                "reasons": [],
                "parts": [{"scope": "整题", "goal": "construct", "model_id": "exponent_laws", "secondary_models": [], "solution_summary": "幂运算。", "anchors": [], "taxonomy_intents": []}],
            },
        ]
        with self.assertRaises(ValueError) as ctx_cls:
            hydrate_and_validate_classification(
                raw_entries=raw_bad_cls,
                ready_by_key=ready_by_key,
                exp_by_id=exp_by_id,
                verdicts_by_key=verdicts,
                valid_curriculum_ids={"pep:8a:16.1"},
                semantic_version=3,
            )
        err_cls = str(ctx_cls.exception)
        self.assertIn("3 validation errors", err_cls)
        self.assertIn("q1 invalid part scope", err_cls)
        self.assertIn("q2 整题 canonical goal 'prove'", err_cls)
        self.assertIn("q3 整题 canonical goal 'construct'", err_cls)

        # 3. hydrate_and_validate_edge_output aggregates ALL errors across multiple pairs in one ValueError!
        docs = {
            k: {"content_digest": str(i) * 64, "asset_hashes": {}}
            for i, k in enumerate(("a", "b", "c", "d"), 1)
        }
        profs = {
            k: {"source_key": k, "status": "usable", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.1"], "parts": [{"scope": "整题", "goal": "calculate", "model_id": "exponent_laws"}]}
            for k in ("a", "b", "c", "d")
        }
        ejob = TransportJob(
            job_id="e_agg_001",
            stage="upgrade_edges_b",
            input_sha256="sha",
            model="gemini-neon-task",
            prompt="p",
            files=[],
            metadata={"batch_id": "e_agg_001", "expected_pairs": [("a", "b"), ("c", "d")], "symmetric_v3": True},
        )
        raw_bad_edge = {
            "batch_id": "e_agg_001",
            "entries": [
                {
                    "source_key": "a",
                    "source_scope": "第（1）问",  # invalid scope!
                    "target_key": "b",
                    "target_scope": "整题",
                    "directed": False,
                    "tier": "reject",
                    "reason_zh": "已核对题面、批准图与解析，当前题对没有足够一致的核心构造或任务，暂不配练。",  # boilerplate!
                    "diff_zh": "不同",  # weak diff!
                },
                # ("c", "d") intentionally missing!
            ],
        }
        with self.assertRaises(ValueError) as ctx_edge:
            hydrate_and_validate_edge_output(
                job=ejob,
                parsed=raw_bad_edge,
                docs_by_key=docs,
                profiles_by_key=profs,
                judged_at="2026-12-21",
                provenance="test",
                strict_v3=True,
            )
        err_edge = str(ctx_edge.exception)
        self.assertIn("4 validation errors", err_edge)
        self.assertIn("Boilerplate reject reason_zh", err_edge)
        self.assertIn("Weak or boilerplate diff_zh", err_edge)
        self.assertIn("Invalid source_scope", err_edge)
        self.assertIn("missing planned directed pairs", err_edge)

    def test_import_edges_twice_and_verify_normalizes_rust_v2_serde_defaults(self) -> None:
        """Regression test covering #51: Rust edges-export omits directed=false / empty inferred_from."""
        import package_store as ps

        d = _fresh_dir("edge_roundtrip_serde_defaults")
        ws = d / "W"
        base = d / "base"
        tmp = d / "tmp"
        ws.mkdir()
        base.mkdir()
        tmp.mkdir()
        (ws / ps.CLONE_MARKER_NAME).write_text(
            json.dumps({"run_id": "r_rt", "base_data_dir": str(base)}),
            encoding="utf-8",
        )
        sidecar_row = {
            "source_key": "a",
            "source_scope": "整题",
            "target_key": "b",
            "target_scope": "整题",
            "tier": "variant",
            "reason_zh": "两题均采用三角形全等判定与对应边转化推导结论。",
            "diff_zh": "本题：给等边条件；候选题：改给角平分线条件。",
            "source_digest": "1" * 64,
            "source_asset_hashes": {},
            "target_digest": "2" * 64,
            "target_asset_hashes": {},
            "judged_at": "2026-12-21",
            "provenance": "test",
            "directed": False,
            "origin": "llm_judge",
            "inferred_from": None,
        }
        # Rust edges-export omits directed=false and inferred_from=None via skip_serializing_if!
        exported_row = {k: v for k, v in sidecar_row.items() if k not in ("directed", "inferred_from")}
        sidecar_path = d / "patch.json"
        sidecar_path.write_text(
            json.dumps({"format": "math-bank-edges", "version": 2, "entries": [sidecar_row]}, ensure_ascii=False),
            encoding="utf-8",
        )
        imp_calls = 0

        def fake_native(cmd, *args, **kwargs):
            nonlocal imp_calls
            if cmd == "edges-validate":
                return {"valid": True, "source_checked": True, "entries": 1}
            if cmd == "edges-import":
                imp_calls += 1
                return {"applied": 1, "unchanged": 0} if imp_calls == 1 else {"applied": 0, "unchanged": 1}
            raise AssertionError(cmd)

        k = ("a", "整题", "b", "整题")
        with patch.object(ps, "native", side_effect=fake_native), \
             patch.object(ps, "checkpoint", return_value=None), \
             patch.object(ps, "export_edges_map", return_value=([exported_row], {k: exported_row})):
            rep = ps.import_edges_twice_and_verify(
                ws=ws,
                sidecar_path=sidecar_path,
                exe=d / "fake.exe",
                tmp_dir=tmp,
                pre_edges_by_k={},
                allow_overwrite_existing=True,
                expected_run_id="r_rt",
            )
        self.assertTrue(rep["roundtrip_verified"])
        self.assertEqual(rep["delta_count"], 1)

        # Regression (#52): compute_v3_firewall_edge_repairs catches newly exposed concept, upward & downward undirected edges
        import upgrade_bank_v3 as ub3

        profs = {
            "q8a": {"source_key": "q8a", "status": "usable", "domain": "geometry", "curriculum_nodes": ["pep:8a:14.2"], "parts": [{"scope": "整题", "goal": "prove", "model_id": "triangle_congruence"}]},
            "q8b": {"source_key": "q8b", "status": "usable", "domain": "geometry", "curriculum_nodes": ["pep:8b:20.1"], "parts": [{"scope": "整题", "goal": "prove", "model_id": "triangle_congruence"}]},
            "qdef": {"source_key": "qdef", "status": "usable", "domain": "geometry", "curriculum_nodes": ["pep:8a:14.2"], "parts": [{"scope": "整题", "goal": "definition", "model_id": "geometry_concepts"}]},
        }
        base_e = {
            "source_scope": "整题",
            "target_scope": "整题",
            "tier": "variant",
            "reason_zh": "旧边。",
            "diff_zh": "本题：旧；候选题：旧。",
            "source_digest": "1" * 64,
            "source_asset_hashes": {},
            "target_digest": "2" * 64,
            "target_asset_hashes": {},
            "judged_at": "2026-12-01",
            "provenance": "old",
        }
        repaired, log = ub3.compute_v3_firewall_edge_repairs(
            edges=[
                {**base_e, "source_key": "q8a", "target_key": "q8b"},  # upward -> related + directed=True
                {**base_e, "source_key": "q8b", "target_key": "q8a"},  # downward undirected -> variant + directed=True
                {**base_e, "source_key": "qdef", "target_key": "q8a"},  # concept firewall -> related
            ],
            profiles_by_key=profs,
            tag_prefix="stage_b",
        )
        self.assertEqual(len(repaired), 3)
        by_pair = {(r["source_key"], r["target_key"]): r for r in repaired}
        self.assertEqual((by_pair[("q8a", "q8b")]["tier"], by_pair[("q8a", "q8b")]["directed"]), ("related", True))
        self.assertEqual((by_pair[("q8b", "q8a")]["tier"], by_pair[("q8b", "q8a")]["directed"]), ("variant", True))
        self.assertEqual(by_pair[("qdef", "q8a")]["tier"], "related")
        self.assertEqual(len(log), 3)

    def test_v3_qpair_dedup_on_cap_dense_prune_and_double_consensus_gating(self) -> None:
        """Regression test covering #62: Q-pair dedup + ON cap + dense reject pruning + double-independent consensus."""
        from package_content import triage_attribution_with_preclassify
        from package_edges import build_edge_jobs, build_v3_cluster_edge_plan, expand_v3_cluster_decisions

        d = _fresh_dir("v3_opt62")
        # 1. Q-pair dedup (3 part-pairs -> 1 Q-pair with candidate_scope_hints) + ON cap + dense mutual-variant pruning
        docs = [
            {"id": i, "source_key": sk, "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": str(i) * 64, "asset_hashes": {}}
            for i, sk in enumerate(("n1", "o_multi", "o_tail_on", "d1", "d2", "d3"), 1)
        ]
        docs_by_key = {x["source_key"]: x for x in docs}
        profs = {
            "n1": {
                "source_key": "n1",
                "status": "usable",
                "domain": "algebra",
                "curriculum_nodes": ["pep:8a:16.3"],
                "parts": [
                    {"scope": "第（1）问", "goal": "calculate", "model_id": "perfect_square_formula"},
                    {"scope": "第（2）问", "goal": "calculate", "model_id": "perfect_square_formula"},
                ],
            },
            "o_multi": {
                "source_key": "o_multi",
                "status": "usable",
                "domain": "algebra",
                "curriculum_nodes": ["pep:8a:16.3"],
                "parts": [
                    {"scope": "第（1）问", "goal": "calculate", "model_id": "perfect_square_formula"},
                    {"scope": "第（2）问", "goal": "calculate", "model_id": "perfect_square_formula"},
                ],
            },
            **{
                sk: {
                    "source_key": sk,
                    "status": "usable",
                    "domain": "algebra",
                    "curriculum_nodes": ["pep:8a:16.3"],
                    "parts": [{"scope": "整题", "goal": "calculate", "model_id": "perfect_square_formula"}],
                }
                for sk in ("o_tail_on", "d1", "d2", "d3")
            },
        }
        # Existing dense mutual-variant clique {d1, d2, d3} (NOT equivalent — never auto-inherited!)
        dense_edges = [
            {"source_key": "d1", "source_scope": "整题", "target_key": "d2", "target_scope": "整题", "tier": "variant", "directed": False, "source_digest": "4" * 64, "source_asset_hashes": {}, "target_digest": "5" * 64, "target_asset_hashes": {}},
            {"source_key": "d1", "source_scope": "整题", "target_key": "d3", "target_scope": "整题", "tier": "variant", "directed": False, "source_digest": "4" * 64, "source_asset_hashes": {}, "target_digest": "6" * 64, "target_asset_hashes": {}},
            {"source_key": "d2", "source_scope": "整题", "target_key": "d3", "target_scope": "整题", "tier": "variant", "directed": False, "source_digest": "5" * 64, "source_asset_hashes": {}, "target_digest": "6" * 64, "target_asset_hashes": {}},
        ]
        cand_doc = {
            "format": "math-bank-candidates",
            "version": 2,
            "documents": docs,
            "clusters": {},
            "sources": [
                {
                    "id": 1,
                    "source_key": "n1",
                    "part_candidates": [
                        {
                            "scope": "第（1）问",
                            "candidates": [
                                {"id": 2, "target_scope": "第（1）问", "score": 0.90, "route": "needs_llm_judge"},
                                {"id": 2, "target_scope": "第（2）问", "score": 0.72, "route": "needs_llm_judge"},
                                {"id": 4, "target_scope": "整题", "score": 0.62, "route": "needs_llm_judge"},  # d1 medoid
                                {"id": 5, "target_scope": "整题", "score": 0.60, "route": "needs_llm_judge"},  # d2 satellite -> prune on reject
                                {"id": 6, "target_scope": "整题", "score": 0.80, "route": "needs_llm_judge"},  # d3 satellite (+0.18 >= +0.12) -> rescue
                            ],
                        },
                        {
                            "scope": "第（2）问",
                            "candidates": [
                                {"id": 2, "target_scope": "第（2）问", "score": 0.84, "route": "needs_llm_judge"},
                            ],
                        },
                    ],
                },
                {
                    "id": 3,
                    "source_key": "o_tail_on",
                    "part_candidates": [
                        {
                            "scope": "整题",
                            "candidates": [
                                {"id": 1, "target_scope": "第（1）问", "score": 0.41, "route": "needs_llm_judge"},  # below on_min_score=0.50 -> skip!
                            ],
                        }
                    ],
                },
            ],
        }
        plan = build_v3_cluster_edge_plan(
            candidates_doc=cand_doc,
            selected_keys=["n1"],
            profiles_by_key=profs,
            existing_edges=dense_edges,
        )
        # 3 part-pairs of (n1, o_multi) collapsed to 1; o_tail_on skipped by ON cap; d2 & d3 deferred behind d1!
        self.assertEqual(plan["counts"]["part_pairs_collapsed_by_qpair_dedup"], 2)
        self.assertEqual([(x["source_key"], x["target_key"]) for x in plan["needs_llm_judge"]], [("n1", "d1"), ("n1", "o_multi")])
        self.assertEqual(len(plan["dense_deferred"]), 2)
        om = [x for x in plan["needs_llm_judge"] if x["target_key"] == "o_multi"][0]
        self.assertEqual(len(om["candidate_scope_hints"]), 3)
        qs = {x["source_key"]: {"id": x["id"], "question_type": "解答题", "pages": [{"html": f"<p>{x['source_key']}</p>"}]} for x in docs}
        drafts = {x["source_key"]: {"draft": {"html": "<p>解：略.</p>"}} for x in docs}
        ejobs = build_edge_jobs(
            work_dir=d / "ej",
            stage_name="sim",
            planned_items=plan["needs_llm_judge"],
            docs_by_key=docs_by_key,
            questions_by_key=qs,
            drafts_by_key=drafts,
            profiles_by_key=profs,
            symmetric_v3=True,
        )
        pkt_txt = Path(ejobs[0].files[1]["path"]).read_text(encoding="utf-8")
        self.assertIn("其他高分候选分问：第（2）问↔第（2）问", pkt_txt)

        # Expand when medoid d1 is judged `reject`: d2 pruned (0 calls!), d3 rescued (+0.18 >= +0.12)
        exp_rej = expand_v3_cluster_decisions(
            v3_plan=plan,
            judged_prototype_edges=[
                {"source_key": "n1", "source_scope": "第（1）问", "target_key": "d1", "target_scope": "整题", "tier": "reject", "directed": False, "reason_zh": "两题具体变换结构不同，不配练。", "diff_zh": "本题：完全平方展开；候选题：因式分解配项。"}
            ],
            docs_by_key=docs_by_key,
            profiles_by_key=profs,
            existing_edges=dense_edges,
            judged_at="2026-12-21",
            provenance="test",
        )
        self.assertEqual(exp_rej["counts"]["dense_pruned"], 1)
        self.assertEqual([x["target_key"] for x in exp_rej["pruned_items"]], ["d2"])
        self.assertEqual([x["target_key"] for x in exp_rej["rescue_judge_items"]], ["d3"])
        self.assertEqual(exp_rej["inherited_edges"], [])

        # Expand when medoid d1 is judged `variant`: NEVER auto-inherits across plain variant dense cluster!
        exp_var = expand_v3_cluster_decisions(
            v3_plan=plan,
            judged_prototype_edges=[
                {"source_key": "n1", "source_scope": "第（1）问", "target_key": "d1", "target_scope": "整题", "tier": "variant", "directed": False, "reason_zh": "两题均用完全平方变形求解。", "diff_zh": "本题：求平方和；候选题：求积。"}
            ],
            docs_by_key=docs_by_key,
            profiles_by_key=profs,
            existing_edges=dense_edges,
            judged_at="2026-12-21",
            provenance="test",
        )
        self.assertEqual(exp_var["inherited_edges"], [])
        self.assertEqual(sorted(x["target_key"] for x in exp_var["spot_check_items"]), ["d2", "d3"])

        # 2. Double-Independent Consensus Gating in triage_attribution_with_preclassify
        exp_by_id = {
            i: {"id": i, "source_key": sk, "expected_revision": 1, "profile_revision": 1, "content_digest": str(i) * 64, "asset_hashes": {}, "answer_digest": "a" * 64, "pages": [{"html": "<p>求值。</p>"}]}
            for i, sk in enumerate(("k_pass_cons", "k_low_score", "k_narrow_margin", "k_disagree"), 1)
        }
        draft_ok = {
            "domain": "algebra",
            "curriculum_nodes": ["pep:8a:16.1"],
            "parts": [{"scope": "整题", "goal": "calculate", "model_id": "exponent_laws", "secondary_models": [], "solution_summary": "同底数幂运算法则。", "taxonomy_intents": ["exponent_notation"]}],
        }
        ready = [{"qid": i, "source_key": sk, "answer_html": "<p>2</p>", "draft_attribution": draft_ok} for i, sk in enumerate(("k_pass_cons", "k_low_score", "k_narrow_margin", "k_disagree"), 1)]
        verdicts = {r["source_key"]: {"origin": "no_reference_solve", "verification": "self_checked", "max_status": "usable", "reasons": [], "provenance_summary": "test"} for r in ready}
        pc_map = {
            "k_pass_cons": {"confidence_band": "medium", "needs_llm": True, "has_images": True, "domain": "algebra", "curriculum_nodes": ["pep:8a:16.1"], "parts": [{"scope": "整题", "suggested_model_id": "exponent_laws", "confidence_score": 0.68, "margin": 0.12}]},
            "k_low_score": {"confidence_band": "medium", "needs_llm": True, "has_images": False, "domain": "algebra", "curriculum_nodes": ["pep:8a:16.1"], "parts": [{"scope": "整题", "suggested_model_id": "exponent_laws", "confidence_score": 0.58, "margin": 0.12}]},
            "k_narrow_margin": {"confidence_band": "medium", "needs_llm": True, "has_images": False, "domain": "algebra", "curriculum_nodes": ["pep:8a:16.1"], "parts": [{"scope": "整题", "suggested_model_id": "exponent_laws", "confidence_score": 0.68, "margin": 0.05}]},
            "k_disagree": {"confidence_band": "medium", "needs_llm": True, "has_images": False, "domain": "algebra", "curriculum_nodes": ["pep:8a:16.1"], "parts": [{"scope": "整题", "suggested_model_id": "scientific_notation", "confidence_score": 0.72, "margin": 0.15}]},
        }
        tr = triage_attribution_with_preclassify(
            ready_answers=ready,
            exp_by_id=exp_by_id,
            verdicts_by_key=verdicts,
            valid_curriculum_ids={"pep:8a:16.1"},
            preclassify_by_key=pc_map,
            semantic_version=3,
            curriculum_kind_by_id={"pep:8a:16.1": "section"},
        )
        self.assertEqual([e["source_key"] for e in tr["auto_accepted_entries"]], ["k_pass_cons"])
        self.assertEqual(tr["stats"]["auto_accept_paths"], {"double_consensus": 1})
        self.assertEqual([a["source_key"] for a in tr["needs_audit_answers"]], ["k_low_score", "k_narrow_margin", "k_disagree"])

    def test_format_fix_self_contained_inline_json_and_followup_duplicate_dedup(self) -> None:
        """Regression test covering #66: self-contained format_fix JSON inline + followup/build_edge_jobs pair dedup."""
        from common import digest
        from package_edges import build_edge_jobs, expand_v3_cluster_decisions
        from web_runner import TransportJob, WebGeminiTransport

        # 1. web_runner._try_same_session_format_fix inlines previous parsed JSON even if Gemini opens a blank chat!
        d = _fresh_dir("reg66_format_fix_and_dedup")
        f = d / "public/q.md"
        f.parent.mkdir(parents=True)
        f.write_text("# Q", encoding="utf-8")
        job = TransportJob(
            job_id="fix_inline_001",
            stage="edges_v3_followup",
            input_sha256="sha66",
            model="gemini-neon-task",
            prompt="judge",
            files=[{"path": str(f.resolve()), "sha256": digest(f)}],
        )
        captured_prompts: list[str] = []

        def fake_tool(name: str, args: dict) -> dict:
            if name == "gemini_list_task_models":
                return {"models": ["gemini-neon-task"]}
            if name == "gemini_run_task":
                captured_prompts.append(str(args.get("prompt") or ""))
                if len(captured_prompts) == 1:
                    return {
                        "status": "succeeded",
                        "task_id": "t_a1",
                        "conversation_id": "conv_a1",
                        "text": '```json\n{"batch_id":"fix_inline_001","entries":[{"id":1},{"id":1}]}\n```',
                    }
                # Self-contained format_fix MUST omit conversation_id (#80: avoids /app/<id> resp_cnt=0 1200s hang)
                # AND inline the full failed JSON directly inside fix_prompt!
                self.assertNotIn("conversation_id", args)
                self.assertFalse(args.get("files"))
                self.assertIn('{"batch_id":"fix_inline_001","entries":[{"id":1},{"id":1}]}', args["prompt"])
                return {
                    "status": "succeeded",
                    "task_id": "t_fix1",
                    "conversation_id": "conv_new_clean",
                    "text": '```json\n{"batch_id":"fix_inline_001","entries":[{"id":1}]}\n```',
                }
            raise AssertionError(name)

        def val_no_dup(_job, parsed):
            if len(parsed.get("entries") or []) != 1:
                raise ValueError("Duplicate logical edge key")

        wt = WebGeminiTransport(lock_path=d / "g.lock", min_pace_seconds=0.0, tool_caller=fake_tool)
        out = wt.run_jobs([job], jobs_root=d / "jobs", allowed_roots=[d / "public"], validate_parsed=val_no_dup)
        self.assertEqual(out["fix_inline_001"], {"batch_id": "fix_inline_001", "entries": [{"id": 1}]})
        fix_log = json.loads((d / "jobs/edges_v3_followup/fix_inline_001/raw_format_fix_1.json").read_text(encoding="utf-8"))
        self.assertTrue(fix_log["inlined_previous_context"])
        self.assertIsNone(fix_log["requested_conversation_id"])

        # 1b. Client-side format_fix timeout cap (#80): hung format_fix bails out promptly & rolls cleanly to attempt 2!
        d_to = _fresh_dir("reg80_format_fix_timeout")
        f_to = d_to / "public/q.md"
        f_to.parent.mkdir(parents=True)
        f_to.write_text("# Q", encoding="utf-8")
        job_to = TransportJob(
            job_id="fix_timeout_001",
            stage="edges_v3_proto",
            input_sha256="sha80",
            model="gemini-neon-task",
            prompt="judge",
            files=[{"path": str(f_to.resolve()), "sha256": digest(f_to)}],
        )
        run_n = 0

        def fake_tool_timeout(name: str, args: dict) -> dict:
            nonlocal run_n
            if name == "gemini_list_task_models":
                return {"models": ["gemini-neon-task"]}
            if name == "gemini_run_task":
                run_n += 1
                if run_n == 1:
                    return {"status": "succeeded", "task_id": "t1", "conversation_id": "c1", "text": "bare non-json"}
                if run_n == 2:
                    # Stuck format_fix on same conversation!
                    return {"status": "running", "task_id": "t_hung_fix"}
                # Clean attempt 2 succeeds immediately!
                return {"status": "succeeded", "task_id": "t_a2", "conversation_id": "c2", "text": '{"batch_id":"fix_timeout_001","entries":[{"id":1}]}'}
            if name == "gemini_task_result":
                return {"status": "running", "task_id": args["task_id"]}
            raise AssertionError(name)

        wt_to = WebGeminiTransport(
            lock_path=d_to / "g.lock",
            workers=2,
            min_pace_seconds=0.0,
            upload_spacing=0.0,
            poll_sleep=0.01,
            format_fix_timeout_seconds=0.05,
            tool_caller=fake_tool_timeout,
        )
        out_to = wt_to.run_jobs([job_to], jobs_root=d_to / "jobs", allowed_roots=[d_to / "public"], validate_parsed=val_no_dup)
        self.assertEqual(out_to["fix_timeout_001"], {"batch_id": "fix_timeout_001", "entries": [{"id": 1}]})
        self.assertEqual(run_n, 3)
        ff_fail = json.loads((d_to / "jobs/edges_v3_proto/fix_timeout_001/format_fix_failed_1.json").read_text(encoding="utf-8"))
        self.assertTrue(ff_fail["timeout"])

        # 2. expand_v3_cluster_decisions AND build_edge_jobs BOTH deduplicate duplicate pairs (exact zero_edge_34 scenario)!
        docs = {
            sk: {"id": i, "source_key": sk, "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": str(i) * 64, "asset_hashes": {}, "approved_images": []}
            for i, sk in enumerate(("n1", "m1", "m2"), 1)
        }
        profs = {
            sk: {"source_key": sk, "status": "usable", "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "parts": [{"scope": "整题", "goal": "calculate", "model_id": "perfect_square_formula"}]}
            for sk in docs
        }
        dup_plan = {
            "clusters": {"c1": {"medoid": ["m1", "整题"], "members": [["m1", "整题"], ["m2", "整题"]]}},
            "auto_inherit_deferred": [
                # Duplicate copies of (n1, m2) as seen in zero_edge_34's pre-#64 plan!
                {"source_key": "n1", "source_scope": "整题", "target_key": "m2", "target_scope": "整题", "cluster_id": "c1", "score": 0.85},
                {"source_key": "n1", "source_scope": "整题", "target_key": "m2", "target_scope": "整题", "cluster_id": "c1", "score": 0.88},
                {"source_key": "m2", "source_scope": "整题", "target_key": "n1", "target_scope": "整题", "cluster_id": "c1", "score": 0.82},
            ],
            "dense_deferred": [],
        }
        exp_dedup = expand_v3_cluster_decisions(
            v3_plan=dup_plan,
            judged_prototype_edges=[
                {"source_key": "n1", "source_scope": "整题", "target_key": "m1", "target_scope": "整题", "tier": "related", "directed": False, "reason_zh": "不同结构。", "diff_zh": "本题：a；候选题：b"}
            ],
            docs_by_key=docs,
            profiles_by_key=profs,
            existing_edges=[],
            judged_at="2026-12-21",
            provenance="test",
        )
        self.assertEqual(len(exp_dedup["rescue_judge_items"]), 1)
        self.assertEqual(exp_dedup["rescue_judge_items"][0]["score"], 0.88)

        # Even if a stale cached expansion file passes duplicate items straight to build_edge_jobs, it deduplicates cleanly!
        qs = {sk: {"id": v["id"], "question_type": "解答题", "pages": [{"html": f"<p>{sk}</p>"}]} for sk, v in docs.items()}
        drafts = {sk: {"draft": {"html": "<p>略</p>"}} for sk in docs}
        ejobs = build_edge_jobs(
            work_dir=d / "ej_dedup",
            stage_name="edges_v3_followup",
            planned_items=[
                {"source_key": "n1", "source_scope": "整题", "target_key": "m2", "target_scope": "整题", "score": 0.85},
                {"source_key": "n1", "source_scope": "整题", "target_key": "m2", "target_scope": "整题", "score": 0.88},
                {"source_key": "m2", "source_scope": "整题", "target_key": "n1", "target_scope": "整题", "score": 0.80},
            ],
            docs_by_key=docs,
            questions_by_key=qs,
            drafts_by_key=drafts,
            profiles_by_key=profs,
            symmetric_v3=True,
        )
        self.assertEqual(len(ejobs), 1)
        self.assertEqual(len(ejobs[0].metadata["expected_pairs"]), 1)

    def test_post_run_p0_p1_zero_loss_optimizations(self) -> None:
        """Verify all #98 post-run zero-loss optimizations (P0-1, P0-2, P0-3, P1-4, P1-5, P1-6, P2-7)."""
        from PIL import Image
        import lint_edges as le
        from package_content import (
            build_classify_jobs,
            hydrate_and_validate_classification,
            render_scoped_classify_catalog_text,
            triage_attribution_with_preclassify,
        )
        from package_edges import (
            build_edge_jobs,
            build_v3_cluster_edge_plan,
            expand_v3_cluster_decisions,
            hydrate_and_validate_edge_output,
        )
        import run_package_v2 as rpv
        import web_runner as wr

        d = _fresh_dir("post_run_p0_p1")

        # --- P0-1: O->N cluster_id bug + medoid self-deferral + zero silent drop ---
        docs_p01 = [
            {"id": i, "source_key": sk, "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": str(i) * 64, "asset_hashes": {}, "approved_images": []}
            for i, sk in enumerate(("new1", "old_single", "med_real", "sat_real", "old_from_on"), 1)
        ]
        docs_p01_by_key = {x["source_key"]: x for x in docs_p01}
        profs_p01 = {
            x["source_key"]: {
                "source_key": x["source_key"],
                "status": "usable",
                "domain": "algebra",
                "curriculum_nodes": ["pep:8a:16.3"],
                "parts": [{"scope": "整题", "goal": "calculate", "model_id": "perfect_square_formula"}],
            }
            for x in docs_p01
        }
        cand_p01 = {
            "documents": docs_p01,
            "clusters": {
                "c_new_singleton": {"prototype_id": 1, "prototype_scope": "整题", "members": [{"id": 1, "scope": "整题"}]},
                "c_old_singleton": {"prototype_id": 2, "prototype_scope": "整题", "members": [{"id": 2, "scope": "整题"}]},
                "c_real_pair": {
                    "prototype_id": 3,
                    "prototype_scope": "整题",
                    "members": [{"id": 3, "scope": "整题"}, {"id": 4, "scope": "整题"}],
                },
            },
            "sources": [
                {
                    "id": 1,
                    "source_key": "new1",
                    "part_candidates": [
                        {
                            "scope": "整题",
                            "candidates": [
                                # Singleton with rust auto_inherit must NEVER defer!
                                {"id": 2, "target_scope": "整题", "cluster_id": "c_old_singleton", "is_prototype": True, "score": 0.88, "route": "auto_inherit"},
                                # Real cluster medoid with rust auto_inherit must go to Wave 1, NEVER self-defer!
                                {"id": 3, "target_scope": "整题", "cluster_id": "c_real_pair", "is_prototype": True, "score": 0.90, "route": "auto_inherit"},
                                # Real cluster non-medoid MUST defer cleanly because med_real is in Wave 1!
                                {"id": 4, "target_scope": "整题", "cluster_id": "c_real_pair", "is_prototype": False, "score": 0.86, "route": "auto_inherit"},
                            ],
                        }
                    ],
                },
                {
                    # O->N row where candidate c is `new1` (carrying `c_new_singleton`): must NOT poison `old_from_on`!
                    "id": 5,
                    "source_key": "old_from_on",
                    "part_candidates": [
                        {
                            "scope": "整题",
                            "candidates": [
                                {"id": 1, "target_scope": "整题", "cluster_id": "c_new_singleton", "is_prototype": True, "score": 0.83, "route": "auto_inherit"},
                            ],
                        }
                    ],
                },
            ],
        }
        plan_p01 = build_v3_cluster_edge_plan(
            candidates_doc=cand_p01,
            selected_keys=["new1"],
            profiles_by_key=profs_p01,
            existing_edges=[],
        )
        wave1_targets = sorted(x["target_key"] for x in plan_p01["needs_llm_judge"])
        self.assertEqual(wave1_targets, ["med_real", "old_from_on", "old_single"])
        self.assertEqual([x["target_key"] for x in plan_p01["auto_inherit_deferred"]], ["sat_real"])
        # Even if a synthetic plan has missing proto_edge, ALL deferred items are rescued (zero silent drops!).
        exp_miss = expand_v3_cluster_decisions(
            v3_plan={
                "clusters": {"c_x": {"medoid": ["med_real", "整题"], "members": [["med_real", "整题"], ["sat_real", "整题"], ["old_single", "整题"]]}},
                "auto_inherit_deferred": [
                    {"source_key": "new1", "source_scope": "整题", "target_key": "sat_real", "target_scope": "整题", "cluster_id": "c_x", "score": 0.86},
                    {"source_key": "new1", "source_scope": "整题", "target_key": "old_single", "target_scope": "整题", "cluster_id": "c_x", "score": 0.82},
                ],
                "dense_deferred": [],
            },
            judged_prototype_edges=[],
            docs_by_key=docs_p01_by_key,
            profiles_by_key=profs_p01,
            existing_edges=[],
            judged_at="2026-12-21",
            provenance="test",
        )
        self.assertEqual(sorted(x["target_key"] for x in exp_miss["rescue_judge_items"]), ["old_single", "sat_real"])

        # --- P0-2: part_curriculum_nodes backfill + [CROSS-GRADE] badge + downward directed=True normalization ---
        exp_mv = {
            10: {
                "id": 10,
                "source_key": "mv_q17",
                "expected_revision": 1,
                "profile_revision": 1,
                "content_digest": "a" * 64,
                "asset_hashes": {},
                "answer_digest": "b" * 64,
                "pages": [{"html": "<p>计算：（1）(a+b)^2；（2）√8+√2。</p>"}],
            }
        }
        ready_mv = {
            "mv_q17": {
                "qid": 10,
                "source_key": "mv_q17",
                "question_type": "解答题",
                "chapter": "综合",
                "lesson": "周末卷",
                "answer_html": "<p>（1）略；（2）3√2。</p>",
                "approved_images": [],
            }
        }
        verdicts_mv = {
            "mv_q17": {
                "max_status": "usable",
                "reasons": [],
                "provenance_summary": "test",
                "origin": "generated_blind",
                "verification": "unverified_new",
            }
        }
        valid_nodes_mv = {"pep:8a:16.3", "pep:8b:19.3"}
        sidecar_mv = hydrate_and_validate_classification(
            raw_entries=[
                {
                    "qid": 10,
                    "source_key": "mv_q17",
                    "domain": "algebra",
                    "curriculum_nodes": ["pep:8a:16.3", "pep:8b:19.3"],
                    "status": "usable",
                    "reasons": [],
                    "parts": [
                        {"scope": "第（1）问", "goal": "calculate", "model_id": "perfect_square_formula", "solution_summary": "展开完全平方。", "taxonomy_intents": ["algebraic_identity"]},
                        {"scope": "第（2）问", "goal": "calculate", "model_id": "radical_add_sub_mixed", "solution_summary": "合并同类二次根式。", "taxonomy_intents": ["radical_manipulation"]},
                    ],
                }
            ],
            ready_by_key=ready_mv,
            exp_by_id=exp_mv,
            verdicts_by_key=verdicts_mv,
            valid_curriculum_ids=valid_nodes_mv,
            semantic_version=3,
        )
        p_mv = sidecar_mv["entries"][0]
        self.assertEqual(p_mv["parts"][0].get("part_curriculum_nodes"), ["pep:8a:16.3"])
        self.assertEqual(p_mv["parts"][1].get("part_curriculum_nodes"), ["pep:8b:19.3"])
        # Because part (1) is now cleanly 8a, undirected edge with an 8a question has 0 cross-grade leak!
        p_8a = {
            "source_key": "q8a_pure",
            "status": "usable",
            "domain": "algebra",
            "curriculum_nodes": ["pep:8a:16.3"],
            "parts": [{"scope": "整题", "goal": "calculate", "model_id": "perfect_square_formula"}],
        }
        p_8b = {
            "source_key": "q8b_pure",
            "status": "usable",
            "domain": "algebra",
            "curriculum_nodes": ["pep:8b:19.3"],
            "parts": [{"scope": "整题", "goal": "calculate", "model_id": "radical_add_sub_mixed"}],
        }
        cg_docs = {
            sk: {"id": i, "source_key": sk, "domain": "algebra", "curriculum_nodes": pr["curriculum_nodes"], "content_digest": str(i) * 64, "asset_hashes": {}, "approved_images": []}
            for i, (sk, pr) in enumerate([("mv_q17", p_mv), ("q8a_pure", p_8a), ("q8b_pure", p_8b)], 1)
        }
        cg_profs = {"mv_q17": p_mv, "q8a_pure": p_8a, "q8b_pure": p_8b}
        cg_qs = {sk: {"id": v["id"], "question_type": "解答题", "pages": [{"html": f"<p>{sk}</p>"}]} for sk, v in cg_docs.items()}
        cg_drafts = {sk: {"draft": {"html": "<p>略</p>"}} for sk in cg_docs}
        cg_jobs = build_edge_jobs(
            work_dir=d / "cg_jobs",
            stage_name="edges_v3_proto",
            planned_items=[
                {"source_key": "q8b_pure", "source_scope": "整题", "target_key": "q8a_pure", "target_scope": "整题", "score": 0.72},
                {"source_key": "q8a_pure", "source_scope": "整题", "target_key": "q8b_pure", "target_scope": "整题", "score": 0.65},
            ],
            docs_by_key=cg_docs,
            questions_by_key=cg_qs,
            drafts_by_key=cg_drafts,
            profiles_by_key=cg_profs,
            symmetric_v3=False,
        )
        cg_pkt = Path(cg_jobs[0].files[1]["path"]).read_text(encoding="utf-8")
        self.assertIn("[CROSS-GRADE 下向复习", cg_pkt)
        self.assertIn("[CROSS-GRADE 上向跨册", cg_pkt)

        # Downward cross-grade (8b -> 8a) with directed=False deterministically upgrades to directed=True in strict_v3!
        cg_sym_jobs = build_edge_jobs(
            work_dir=d / "cg_sym",
            stage_name="edges_v3_proto",
            planned_items=[{"source_key": "q8b_pure", "source_scope": "整题", "target_key": "q8a_pure", "target_scope": "整题", "score": 0.72}],
            docs_by_key=cg_docs,
            questions_by_key=cg_qs,
            drafts_by_key=cg_drafts,
            profiles_by_key=cg_profs,
            symmetric_v3=True,
        )
        hydrated_down = hydrate_and_validate_edge_output(
            job=cg_sym_jobs[0],
            parsed={
                "batch_id": cg_sym_jobs[0].job_id,
                "entries": [
                    {
                        "source_key": "q8b_pure",
                        "source_scope": "整题",
                        "target_key": "q8a_pure",
                        "target_scope": "整题",
                        "directed": False,
                        "tier": "variant",
                        "reason_zh": "八下综合运算复习八上完全平方展开结构，可作下向巩固变式练习。",
                        "diff_zh": "本题：含二次根式系数；候选题：纯整式系数。",
                    }
                ],
            },
            docs_by_key=cg_docs,
            profiles_by_key=cg_profs,
            judged_at="2026-12-21",
            provenance="test",
            strict_v3=True,
        )
        self.assertTrue(hydrated_down[0]["directed"])
        lrep_down = le.lint_entries(hydrated_down, cg_profs, strict_v3=True)
        self.assertEqual(lrep_down["error_count"], 0)

        # --- P0-3: Score-gated dense deferral (>=0.85 stays Wave-1) + related-medoid selective pruning ---
        dense_keys = ("n_new", "hi_m", "hi_s", "lo_m", "lo_s1_keep", "lo_s2_prune", "lo_s3_delta")
        dense_docs = [
            {"id": i, "source_key": sk, "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": str(i) * 64, "asset_hashes": {}, "approved_images": []}
            for i, sk in enumerate(dense_keys, 1)
        ]
        dense_docs_by_key = {x["source_key"]: x for x in dense_docs}
        dense_profs = {
            x["source_key"]: {
                "source_key": x["source_key"],
                "status": "usable",
                "domain": "algebra",
                "curriculum_nodes": ["pep:8a:16.3"],
                "parts": [{"scope": "整题", "goal": "calculate", "model_id": "perfect_square_formula"}],
            }
            for x in dense_docs
        }
        # Two dense clusters: hi (size 2, mutual variant -> actually size>=3 needed for dense cluster!)
        # Make hi_cluster size 3 (hi_m, hi_s, hi_s2) and lo_cluster size 4 (lo_m, lo_s1_keep, lo_s2_prune, lo_s3_delta).
        dense_keys2 = ("n_new", "hi_m", "hi_s1", "hi_s2", "lo_m", "lo_s1_keep", "lo_s2_prune", "lo_s3_delta")
        dense_docs2 = [
            {"id": i, "source_key": sk, "domain": "algebra", "curriculum_nodes": ["pep:8a:16.3"], "content_digest": str(i) * 64, "asset_hashes": {}, "approved_images": []}
            for i, sk in enumerate(dense_keys2, 1)
        ]
        dense_docs2_by_key = {x["source_key"]: x for x in dense_docs2}
        dense_profs2 = {
            x["source_key"]: {
                "source_key": x["source_key"],
                "status": "usable",
                "domain": "algebra",
                "curriculum_nodes": ["pep:8a:16.3"],
                "parts": [{"scope": "整题", "goal": "calculate", "model_id": "perfect_square_formula"}],
            }
            for x in dense_docs2
        }
        dense_existing: list[dict] = []
        for clique in (("hi_m", "hi_s1", "hi_s2"), ("lo_m", "lo_s1_keep", "lo_s2_prune", "lo_s3_delta")):
            for a in clique:
                for b in clique:
                    if a != b:
                        dense_existing.append(
                            {
                                "source_key": a,
                                "source_scope": "整题",
                                "target_key": b,
                                "target_scope": "整题",
                                "tier": "variant",
                                "directed": False,
                                "source_digest": dense_docs2_by_key[a]["content_digest"],
                                "source_asset_hashes": {},
                                "target_digest": dense_docs2_by_key[b]["content_digest"],
                                "target_asset_hashes": {},
                            }
                        )
        cand_p03 = {
            "documents": dense_docs2,
            "clusters": {},
            "sources": [
                {
                    "id": 1,
                    "source_key": "n_new",
                    "part_candidates": [
                        {
                            "scope": "整题",
                            "candidates": [
                                # High-score dense cluster (rep_score=0.88 >= 0.85): ALL stay directly in Wave 1!
                                {"id": 2, "target_scope": "整题", "score": 0.88, "route": "needs_llm_judge"},
                                {"id": 3, "target_scope": "整题", "score": 0.87, "route": "needs_llm_judge"},
                                {"id": 4, "target_scope": "整题", "score": 0.86, "route": "needs_llm_judge"},
                                # Lower-score dense cluster (rep_score=0.65 < 0.85): satellites deferred!
                                {"id": 5, "target_scope": "整题", "score": 0.65, "route": "needs_llm_judge"},
                                {"id": 6, "target_scope": "整题", "score": 0.78, "route": "needs_llm_judge"},  # rank 1 & >=0.75 & +0.13>=+0.12 -> kept!
                                {"id": 7, "target_scope": "整题", "score": 0.66, "route": "needs_llm_judge"},  # rank 3 & <rep+0.12 -> pruned on related!
                                {"id": 8, "target_scope": "整题", "score": 0.76, "route": "needs_llm_judge"},  # rank 2, 0.76 < 0.77 (0.65+0.12) -> pruned on related!
                            ],
                        }
                    ],
                }
            ],
        }
        plan_p03 = build_v3_cluster_edge_plan(
            candidates_doc=cand_p03,
            selected_keys=["n_new"],
            profiles_by_key=dense_profs2,
            existing_edges=dense_existing,
        )
        w1_p03 = sorted(x["target_key"] for x in plan_p03["needs_llm_judge"])
        # High-score cluster members (hi_m, hi_s1, hi_s2) ALL stay in Wave 1; lo cluster keeps only lo_m in Wave 1!
        self.assertEqual(w1_p03, ["hi_m", "hi_s1", "hi_s2", "lo_m"])
        self.assertEqual(sorted(x["target_key"] for x in plan_p03["dense_deferred"]), ["lo_s1_keep", "lo_s2_prune", "lo_s3_delta"])
        exp_rel = expand_v3_cluster_decisions(
            v3_plan=plan_p03,
            judged_prototype_edges=[
                {"source_key": "n_new", "source_scope": "整题", "target_key": "lo_m", "target_scope": "整题", "tier": "related", "directed": False, "reason_zh": "仅同属整式变形章节，核心步骤不同。", "diff_zh": "本题：求值；候选题：化简。"}
            ],
            docs_by_key=dense_docs2_by_key,
            profiles_by_key=dense_profs2,
            existing_edges=dense_existing,
            judged_at="2026-12-21",
            provenance="test",
        )
        self.assertEqual([x["target_key"] for x in exp_rel["rescue_judge_items"]], ["lo_s1_keep"])
        self.assertEqual(sorted(x["target_key"] for x in exp_rel["pruned_items"]), ["lo_s2_prune", "lo_s3_delta"])
        self.assertEqual(exp_rel["counts"]["dense_related_pruned"], 2)

        # --- P1-5 & P2-7: MathML (1) card warning + single-part normalization + catalog partition + band-aware telemetry ---
        exp_mathml = {
            20: {
                "id": 20,
                "source_key": "mml_single",
                "expected_revision": 1,
                "profile_revision": 1,
                "content_digest": "c" * 64,
                "asset_hashes": {},
                "answer_digest": "d" * 64,
                "pages": [{"html": "<p>计算：<math><mrow><mo>(</mo><mn>1</mn><mo>)</mo><mi>x</mi></mrow></math></p>"}],
            }
        }
        ready_mathml = {
            "mml_single": {
                "qid": 20,
                "source_key": "mml_single",
                "question_type": "计算题",
                "chapter": "第16章",
                "lesson": "16.1",
                "answer_html": "<p>解：x。</p>",
                "approved_images": [],
            }
        }
        curr_info_mml = {"nodes_sha256": "0" * 64, "hierarchy": [{"id": "pep:8a:16.1", "volume": "8a", "kind": "section", "path_zh": "八上/16.1"}]}
        cat_txt = render_scoped_classify_catalog_text(
            curriculum_info=curr_info_mml,
            items=[ready_mathml["mml_single"]],
            scoped=True,
        )
        self.assertIn("## 当前册次优先模型", cat_txt)
        self.assertIn("## 跨册备用模型", cat_txt)
        from common import digest as _digest
        cls_jobs_mml = build_classify_jobs(
            work_dir=d,
            ready_answers=[ready_mathml["mml_single"]],
            exp_by_id=exp_mathml,
            tikz_pngs_by_key={},
            curriculum_info=curr_info_mml,
            scoped_catalog=True,
        )
        cls_pkt = Path(cls_jobs_mml[0].files[1]["path"]).read_text(encoding="utf-8")
        self.assertIn("part_curriculum_nodes", cls_pkt)
        self.assertIn("【分问硬红线】", cls_pkt)

        # Single-element 第（1）问 -> 整题 normalized ONLY when allowed_scopes == {'整题'}
        hyd_norm = hydrate_and_validate_classification(
            raw_entries=[
                {
                    "qid": 20,
                    "source_key": "mml_single",
                    "domain": "algebra",
                    "curriculum_nodes": ["pep:8a:16.1"],
                    "status": "usable",
                    "reasons": [],
                    "parts": [{"scope": "第（1）问", "goal": "calculate", "model_id": "exponent_laws", "solution_summary": "同底数幂运算。", "taxonomy_intents": ["exponent_notation"]}],
                }
            ],
            ready_by_key=ready_mathml,
            exp_by_id=exp_mathml,
            verdicts_by_key={
                "mml_single": {
                    "max_status": "usable",
                    "reasons": [],
                    "provenance_summary": "test",
                    "origin": "generated_blind",
                    "verification": "unverified_new",
                }
            },
            valid_curriculum_ids={"pep:8a:16.1"},
            semantic_version=3,
        )
        self.assertEqual(hyd_norm["entries"][0]["parts"][0]["scope"], "整题")
        # Multi-element split on allowed=['整题'] MUST still fail!
        with self.assertRaises(ValueError):
            hydrate_and_validate_classification(
                raw_entries=[
                    {
                        "qid": 20,
                        "source_key": "mml_single",
                        "domain": "algebra",
                        "curriculum_nodes": ["pep:8a:16.1"],
                        "status": "usable",
                        "reasons": [],
                        "parts": [
                            {"scope": "第（1）问", "goal": "calculate", "model_id": "exponent_laws", "solution_summary": "a", "taxonomy_intents": ["exponent_notation"]},
                            {"scope": "第（2）问", "goal": "calculate", "model_id": "exponent_laws", "solution_summary": "b", "taxonomy_intents": ["exponent_notation"]},
                        ],
                    }
                ],
                ready_by_key=ready_mathml,
                exp_by_id=exp_mathml,
                verdicts_by_key={
                "mml_single": {
                    "max_status": "usable",
                    "reasons": [],
                    "provenance_summary": "test",
                    "origin": "generated_blind",
                    "verification": "unverified_new",
                }
            },
                valid_curriculum_ids={"pep:8a:16.1"},
                semantic_version=3,
            )

        # P2-7 band-aware telemetry reason key when pc_conf == 'medium'
        triage_med = triage_attribution_with_preclassify(
            ready_answers=[
                {
                    **ready_mathml["mml_single"],
                    "draft_attribution": {
                        "domain": "algebra",
                        "curriculum_nodes": ["pep:8a:16.1"],
                        "parts": [{"scope": "整题", "goal": "calculate", "model_id": "exponent_laws", "solution_summary": "幂运算", "taxonomy_intents": ["exponent_notation"]}],
                    },
                }
            ],
            exp_by_id=exp_mathml,
            verdicts_by_key={
                "mml_single": {
                    "max_status": "usable",
                    "reasons": [],
                    "provenance_summary": "test",
                    "origin": "generated_blind",
                    "verification": "unverified_new",
                }
            },
            preclassify_by_key={
                "mml_single": {
                    "confidence_band": "medium",
                    "domain": "algebra",
                    "curriculum_nodes": ["pep:8a:16.1"],
                    "parts": [{"scope": "整题", "suggested_model_id": "polynomial_ops", "suggested_goal": "calculate", "score": 0.70, "margin": 0.10}],
                }
            },
            preflight_by_key={},
            valid_curriculum_ids={"pep:8a:16.1"},
        )
        med_reasons = triage_med["audit_reasons_by_key"]["mml_single"]
        self.assertTrue(any(r.startswith("preclassify_medium_model_disagree:") for r in med_reasons), med_reasons)
        self.assertFalse(any("preclassify_high_" in r for r in med_reasons), med_reasons)

        # --- P1-4 & P1-6: locked default threshold=18 + max_figs_per_img_job + Drive max_files env + workers default 3 + breather + TASK_NO_NEW_RESPONSE ---
        from package_edges import DEFAULT_EDGE_INDIVIDUAL_DRIVE_URL_THRESHOLD
        self.assertEqual(DEFAULT_EDGE_INDIVIDUAL_DRIVE_URL_THRESHOLD, 18)
        self.assertEqual(rpv.default_web_workers(), 3)
        env_p14 = wr.build_mcp_server_env(workers=3, max_files=26, base_env={}, mcp_config_path=d / "none.json")
        self.assertEqual(env_p14["GEMINI_MCP_DRIVE_MAX_FILES"], "26")
        self.assertTrue(wr._is_transient_transport_error({"status": "failed", "error": {"message": "TASK_NO_NEW_RESPONSE: idle"}}))

        # Test max_figs_per_img_job keeps unique figures <= threshold so individual Drive URLs trigger (0 SHEET_*!)
        img_dir = d / "figs"
        img_dir.mkdir(parents=True, exist_ok=True)
        img_docs: dict[str, dict] = {}
        img_profs: dict[str, dict] = {}
        img_qs: dict[str, dict] = {}
        img_drafts: dict[str, dict] = {}
        for i in range(1, 7):
            fp = img_dir / f"f{i}.png"
            Image.new("RGB", (32, 32), (i * 30, 100, 150)).save(fp)
            sk = f"ig{i}"
            img_docs[sk] = {"id": i, "source_key": sk, "domain": "geometry", "curriculum_nodes": ["pep:8a:14.2"], "content_digest": str(i) * 64, "asset_hashes": {fp.name: _digest(fp)}, "approved_images": [str(fp)]}
            img_profs[sk] = {"source_key": sk, "status": "usable", "domain": "geometry", "curriculum_nodes": ["pep:8a:14.2"], "parts": [{"scope": "整题", "goal": "prove", "model_id": "triangle_congruence"}]}
            img_qs[sk] = {"id": i, "question_type": "解答题", "pages": [{"html": f"<p>{sk}</p>"}]}
            img_drafts[sk] = {"draft": {"html": "<p>略</p>"}}
        img_jobs = build_edge_jobs(
            work_dir=d / "img_p14",
            stage_name="edges_v3_proto",
            planned_items=[
                {"source_key": "ig1", "source_scope": "整题", "target_key": "ig2", "target_scope": "整题", "score": 0.8},
                {"source_key": "ig3", "source_scope": "整题", "target_key": "ig4", "target_scope": "整题", "score": 0.8},
                {"source_key": "ig5", "source_scope": "整题", "target_key": "ig6", "target_scope": "整题", "score": 0.8},
            ],
            docs_by_key=img_docs,
            questions_by_key=img_qs,
            drafts_by_key=img_drafts,
            profiles_by_key=img_profs,
            edge_individual_drive_urls=True,
            individual_drive_url_threshold=4,
            max_figs_per_img_job=4,
            symmetric_v3=True,
        )
        self.assertEqual(len(img_jobs), 2)
        for j in img_jobs:
            self.assertTrue(j.metadata.get("individual_drive_urls"))
            self.assertFalse(any("SHEET_" in Path(f["path"]).name for f in j.files))

        # Periodic breather triggers at cooldown_every_n_calls without affecting normal short runs
        wt_br = wr.WebGeminiTransport(
            lock_path=d / "br.lock",
            min_pace_seconds=0.0,
            cooldown_every_n_calls=2,
            cooldown_seconds=5.0,
            tool_caller=lambda n, a: {"status": "succeeded", "text": "{}"},
        )
        wt_br._record_remote_call_completed()
        self.assertEqual(wt_br._rate_limit_until, 0.0)
        wt_br._record_remote_call_completed()
        self.assertGreater(wt_br._rate_limit_until, 0.0)


if __name__ == "__main__":
    unittest.main(verbosity=2)
