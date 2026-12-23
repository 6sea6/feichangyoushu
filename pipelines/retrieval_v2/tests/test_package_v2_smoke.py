"""Real F-drive full-bank cloned CLI end-to-end smoke tests for Retrieval V2 package pipeline.

Runs against REAL `feichang-math.exe` and a strictly isolated F-drive clone of
`dev-runtime/test-data/workspace` (2,185 questions). Verifies source DB SHA-256
unchanged before and after every test, and cleans up temp clones on exit.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import unittest

PIPE_DIR = Path(__file__).resolve().parents[1]
PROJECT_DIR = PIPE_DIR.parents[1]
if str(PIPE_DIR) not in sys.path:
    sys.path.insert(0, str(PIPE_DIR))

BASE_WS = PROJECT_DIR / "dev-runtime/test-data/workspace"
SMOKE_ROOT = Path("F:/LAB/AGENT/antigravity/scratch/pkg_v2_smoke_tests")


def _sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _fresh_dir(name: str) -> Path:
    d = SMOKE_ROOT / name
    if d.exists():
        shutil.rmtree(d)
    d.mkdir(parents=True, exist_ok=True)
    return d


def _pick_smoke_exe() -> tuple[Path, bool]:
    """Always use auto-resolved fresh EXE (never silently run stale binaries over newer DB schema)."""
    import package_store as ps

    info = ps.resolve_exe(allow_stale_exe=False)
    return Path(info["resolved_path"]), False


def _write_synthetic_edge_replays(
    *,
    batch_dir: Path,
    replay_dir: Path,
    stage_name: str,
    planned_items: list[dict],
    docs_by_key: dict[str, dict],
    questions_by_key: dict[str, dict],
    drafts_by_key: dict[str, dict],
    profiles_by_key: dict[str, dict],
) -> None:
    """Write deterministic schema-valid synthetic replay judgments for protocol/pipeline smoke testing."""
    from lint_edges import (
        ch_bucket,
        concept_scope,
        has_8b_theorem_node,
        is_8a_only,
        is_forward_cross_grade,
        task_kind_class,
        valid_scopes,
    )
    from package_edges import build_edge_jobs

    jobs = build_edge_jobs(
        work_dir=batch_dir,
        stage_name=stage_name,
        planned_items=planned_items,
        docs_by_key=docs_by_key,
        questions_by_key=questions_by_key,
        drafts_by_key=drafts_by_key,
        profiles_by_key=profiles_by_key,
    )
    out_stage = replay_dir / stage_name
    out_stage.mkdir(parents=True, exist_ok=True)
    for job in jobs:
        entries = []
        for idx, (sk, tk) in enumerate(job.metadata["expected_pairs"]):
            sp = profiles_by_key[sk]
            tp = profiles_by_key[tk]
            ss = "整题" if len(sp["parts"]) == 1 else sp["parts"][0]["scope"]
            ts = "整题" if len(tp["parts"]) == 1 else tp["parts"][0]["scope"]
            if ss not in valid_scopes(sp):
                ss = "整题"
            if ts not in valid_scopes(tp):
                ts = "整题"

            # Respect concept/task_kind firewall, domain, 6-vol cross-grade, ch16/17, and asymmetric multipart rules.
            sb, tb = ch_bucket(sp), ch_bucket(tp)
            fwd_cg, _ = is_forward_cross_grade(sp, tp, ss, ts)
            bad_default = (
                sp["domain"] != tp["domain"]
                or concept_scope(sp, ss) != concept_scope(tp, ts)
                or task_kind_class(sp, ss) != task_kind_class(tp, ts)
                or (is_8a_only(sp) and has_8b_theorem_node(tp))
                or fwd_cg
                or ("16" in sb and "17" not in sb and "17" in tb and "16" not in tb)
                or ("17" in sb and "16" not in sb and "16" in tb and "17" not in tb)
                or (len(sp["parts"]) > 1 and ss == "整题" and len(tp["parts"]) == 1)
                or (len(tp["parts"]) > 1 and ts == "整题" and len(sp["parts"]) == 1)
            )
            if bad_default:
                tier = "reject"
                reason = "两题考查结构或阶段边界不满足同型配练条件，不建议直接互推。"
                diff = "本题：侧重当前学段与目标结构；候选题：核心前置条件或构造路径不同。"
            elif idx % 3 == 0:
                tier = "variant"
                reason = "两题均采用同类核心几何或代数变形方法求解目标量，核心构造一致。"
                diff = "本题：采用常规给定条件求解；候选题：交换已知量与所求条件构成同型变式。"
            else:
                tier = "related"
                reason = "两题在局部步骤上涉及相近公式或辅助思路，可作为延伸参考练习。"
                diff = "本题：以直接推导为主；候选题：增加综合变形环节适合作为相关参考。"

            entries.append(
                {
                    "source_key": sk,
                    "source_scope": ss,
                    "target_key": tk,
                    "target_scope": ts,
                    "tier": tier,
                    "reason_zh": reason,
                    "diff_zh": diff,
                }
            )
        (out_stage / f"{job.job_id}.json").write_text(
            json.dumps({"batch_id": job.job_id, "entries": entries}, ensure_ascii=False, indent=2),
            encoding="utf-8",
        )


def _build_mini_v3_zip(
    *,
    exe: Path,
    stage_dir: Path,
    output_zip: Path,
    revision: int,
    q1_answer_html: str,
    q2_stem_extra: str = "",
) -> Path:
    manifest = {
        "id": "smoke-pkg-v2",
        "title": "烟测新包示例",
        "chapters": [
            {
                "id": "ch1",
                "title": "第1章 烟测章",
                "lessons": [
                    {
                        "id": "l1",
                        "title": "1.1 综合烟测",
                        "sections": [
                            {
                                "id": "s1",
                                "title": "基础练习",
                                "questions": [
                                    {
                                        "id": "sq1",
                                        "number": "1",
                                        "question_type": "选择题",
                                        "answer_html": q1_answer_html,
                                        "pages": [
                                            {
                                                "id": "sq1-p1",
                                                "layout": "options",
                                                "html": (
                                                    '<p>已知三角形两个内角分别为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>58</mn><mo>°</mo></mrow></math> 和 '
                                                    '<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>62</mn><mo>°</mo></mrow></math>，则第三个内角的度数为（　　）.</p>'
                                                    '<div class="options"><div class="option">A. 50°</div><div class="option">B. 55°</div>'
                                                    '<div class="option">C. 60°</div><div class="option">D. 65°</div></div>'
                                                ),
                                                "figures": [],
                                            }
                                        ],
                                    },
                                    {
                                        "id": "sq2",
                                        "number": "2",
                                        "question_type": "填空题",
                                        "answer_html": "<p>0.5；0</p>",
                                        "pages": [
                                            {
                                                "id": "sq2-p1",
                                                "layout": "text",
                                                "html": (
                                                    f'<p>如图，在数轴上画出点 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>A</mi></mrow></math> 表示 '
                                                    f'<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mfrac><mrow><mn>1</mn></mrow><mrow><mn>2</mn></mrow></mfrac></mrow></math>，'
                                                    f'则点 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>A</mi></mrow></math> 对应的数为<span class="blank"></span>，'
                                                    f'原点对应的数为<span class="blank"></span>.{q2_stem_extra}</p>'
                                                ),
                                                "figures": [],
                                            }
                                        ],
                                    },
                                    {
                                        "id": "sq3",
                                        "number": "3",
                                        "question_type": "解答题",
                                        "pages": [
                                            {
                                                "id": "sq3-p1",
                                                "layout": "text",
                                                "html": (
                                                    '<p>因式分解：<math xmlns="http://www.w3.org/1998/Math/MathML">'
                                                    '<mrow><msup><mi>x</mi><mn>3</mn></msup><mo>−</mo><mn>2</mn><msup><mi>x</mi><mn>2</mn></msup><mi>y</mi><mo>+</mo><mi>x</mi><msup><mi>y</mi><mn>2</mn></msup></mrow></math>.</p>'
                                                ),
                                                "figures": [],
                                            }
                                        ],
                                    },
                                ],
                            }
                        ],
                    }
                ],
            }
        ],
    }
    stage_dir.mkdir(parents=True, exist_ok=True)
    m_path = stage_dir / f"manifest_r{revision}.json"
    a_path = stage_dir / f"assets_r{revision}.json"
    m_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8")
    a_path.write_text("[]", encoding="utf-8")
    res = subprocess.run(
        [
            str(exe),
            "course",
            "build",
            "--manifest",
            str(m_path.resolve()),
            "--assets",
            str(a_path.resolve()),
            "--output",
            str(output_zip.resolve()),
            "--revision",
            str(revision),
            "--overwrite",
        ],
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    if res.returncode != 0 or not output_zip.is_file():
        raise RuntimeError(f"course build failed: {res.stderr or res.stdout}")
    return output_zip


REAL_MINIMAL_TIKZ_TEX = r"""\documentclass[tikz,border=2pt]{standalone}
\usepackage{fontspec}
\usepackage{unicode-math}
\setmainfont{Times New Roman}
\setmathfont{latinmodern-math.otf}
\setmathfont[range=up]{Times New Roman}
\setmathfont[range=it]{Times New Roman Italic}
\setmathfont[range={"002B,"002D,"003D,"0028,"0029,"2212}]{Times New Roman}
\begin{document}
\begin{tikzpicture}[x=1.2cm,y=1.2cm]
  \draw[line width=1.15pt,-latex] (-0.6,0) -- (1.6,0);
  \draw[line width=0.85pt] (0,0) -- (0,0.12);
  \draw[line width=0.85pt] (0.5,0) -- (0.5,0.12);
  \draw[line width=0.85pt] (1.0,0) -- (1.0,0.12);
  \fill (0.5,0) circle (1.6pt);
  \node[below] at (0,0) {$0$};
  \node[above] at (0.5,0.12) {$A$};
  \node[below] at (1.0,0) {$1$};
\end{tikzpicture}
\end{document}
"""


class TestPackageV2FullBankSmoke(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.source_sha_before = _sha256(BASE_WS / "bank.sqlite3")
        cls.exe, cls.allow_stale = _pick_smoke_exe()

    @classmethod
    def tearDownClass(cls) -> None:
        source_sha_after = _sha256(BASE_WS / "bank.sqlite3")
        assert source_sha_after == cls.source_sha_before, "CRITICAL: Protected base bank.sqlite3 changed!"
        if SMOKE_ROOT.exists():
            shutil.rmtree(SMOKE_ROOT, ignore_errors=True)

    def test_a_edges_only_week15_full_bank_replay(self) -> None:
        import package_store as ps
        import run_package_v2 as rpv

        bdir = _fresh_dir("smoke_week15_edges_only")
        replay_dir = bdir / "_synthetic_replay"

        manifest = rpv.cmd_plan(
            mode="edges-only",
            batch_dir=bdir,
            base_data_dir=BASE_WS,
            course_id="g8-term1-week15",
            exe_path=self.exe,
            allow_stale_exe=self.allow_stale,
            top_k=12,
        )
        self.assertEqual(manifest["state"], "PLANNED_EDGES")
        self.assertEqual(len(manifest["selected_keys"]), 25)
        self.assertEqual(len(manifest["eligible_keys_precheck"]), 25)

        # Stage RECALL on real full bank (dynamic baseline usable count).
        b0_state = ps.read_all_questions_and_enrichment(Path(manifest["b0"]))
        baseline_usable = sum(1 for r in b0_state["profiles_by_key"].values() if r.get("state") == "usable")
        baseline_edges = int(manifest["baseline_edge_count"])
        manifest = rpv.cmd_run(batch_dir=bdir, provider="replay", until_stage="RECALL")
        counts = manifest["stages"]["recall"]["counts"]
        self.assertEqual(counts["corpus_usable_U"], baseline_usable)
        self.assertEqual(counts["eligible_N"], 25)
        self.assertEqual(counts["plan_A_count"] + counts["plan_B_count"], counts["total_planned_directions"])

        # Prepare synthetic valid replay for Plan A (bidirectional mutual pairs) -> run through MIRROR.
        from package_edges import prepare_bidirectional_plan

        w = Path(manifest["w"])
        cand_doc = json.loads((bdir / "private/candidates_full.json").read_text(encoding="utf-8"))
        edge_plan = json.loads((bdir / "private/edge_plan.json").read_text(encoding="utf-8"))
        bidir_plan = prepare_bidirectional_plan(edge_plan)
        ws_state = ps.read_all_questions_and_enrichment(w)
        live_profiles = {sk: {**rec["profile"], "status": rec["state"]} for sk, rec in ws_state["profiles_by_key"].items()}
        docs_by_key = {d["source_key"]: d for d in cand_doc["documents"]}

        _write_synthetic_edge_replays(
            batch_dir=bdir,
            replay_dir=replay_dir,
            stage_name="edges_a",
            planned_items=bidir_plan["plan_a_items"],
            docs_by_key=docs_by_key,
            questions_by_key=ws_state["questions_by_key"],
            drafts_by_key=ws_state["drafts_by_key"],
            profiles_by_key=live_profiles,
        )
        manifest = rpv.cmd_run(
            batch_dir=bdir,
            provider="replay",
            replay_dir=replay_dir,
            until_stage="MIRROR",
            judged_at="2026-12-16",
        )
        mirror_doc = json.loads((bdir / "private/mirror_audit.json").read_text(encoding="utf-8"))
        self.assertEqual(
            mirror_doc.get("bidirectional_covered_count", 0) + mirror_doc["mirrored_count"] + mirror_doc["remaining_count"],
            counts["plan_B_count"],
        )

        # Prepare synthetic replay for unmirrored Plan B -> finish VERIFY_EDGES + PUBLISH!
        _write_synthetic_edge_replays(
            batch_dir=bdir,
            replay_dir=replay_dir,
            stage_name="edges_b",
            planned_items=mirror_doc["remaining_plan_b"],
            docs_by_key=docs_by_key,
            questions_by_key=ws_state["questions_by_key"],
            drafts_by_key=ws_state["drafts_by_key"],
            profiles_by_key=live_profiles,
        )
        manifest = rpv.cmd_run(
            batch_dir=bdir,
            provider="replay",
            replay_dir=replay_dir,
            judged_at="2026-12-16",
        )
        self.assertEqual(manifest["state"], "PUBLISHED")
        imp = manifest["stages"]["verify_edges"]["import_roundtrip"]
        self.assertTrue(imp["roundtrip_verified"])
        self.assertEqual(imp["pre_count"], baseline_edges)
        expected_delta = counts["total_planned_directions"]
        self.assertEqual(imp["delta_count"], expected_delta)
        self.assertEqual(imp["post_count"], baseline_edges + expected_delta)
        self.assertEqual(imp["second_import"]["applied"], 0)
        self.assertEqual(imp["second_import"]["unchanged"], expected_delta)

        deliver = manifest["stages"]["verify_edges"]["deliverables"]
        self.assertEqual(deliver["full_count"], expected_delta)
        self.assertFalse((bdir / "publish/package_retrieval_v2.json").exists())

        ver = rpv.cmd_verify(batch_dir=bdir)
        self.assertTrue(ver["ok"])
        self.assertEqual(_sha256(BASE_WS / "bank.sqlite3"), self.source_sha_before)

    def test_b_new_package_full_lifecycle_real_tikz_update_and_empty_db(self) -> None:
        import package_store as ps
        import run_package_v2 as rpv

        root = _fresh_dir("smoke_new_package")
        zip_v1 = _build_mini_v3_zip(
            exe=self.exe,
            stage_dir=root / "zips",
            output_zip=root / "zips/smoke_pkg_v1.zip",
            revision=1,
            q1_answer_html="<p>C</p>",
        )
        bdir = root / "batch_v1"
        replay_dir = root / "replay_v1"

        manifest = rpv.cmd_plan(
            mode="package",
            batch_dir=bdir,
            base_data_dir=BASE_WS,
            zip_path=zip_v1,
            exe_path=self.exe,
            allow_stale_exe=self.allow_stale,
            top_k=12,
        )
        self.assertEqual(manifest["state"], "PLANNED")
        self.assertEqual(manifest["course_reconciled_counts"]["new"], 3)
        self.assertEqual(manifest["curriculum_nodes_count"], 333)
        self.assertEqual(manifest["prepare_summary"]["sealed_reference_count"], 2)
        self.assertEqual(manifest["prepare_summary"]["no_reference_count"], 1)

        # Build clean replay output for solve batch (Q2 requests 1 real TikZ figure!).
        bman = json.loads((bdir / "batches/manifest.json").read_text(encoding="utf-8"))
        self.assertEqual(len(bman), 1)
        bid = bman[0]["batch_id"]
        q_by_sk = {q["source_key"]: q for q in bman[0]["questions"]}
        q1 = q_by_sk["course:smoke-pkg-v2:sq1"]
        q2 = q_by_sk["course:smoke-pkg-v2:sq2"]
        q3 = q_by_sk["course:smoke-pkg-v2:sq3"]
        q2_stem = f"q{q2['qid']}"

        solve_reply = {
            "batch_id": bid,
            "answers": [
                {
                    "qid": q1["qid"],
                    "source_key": q1["source_key"],
                    "answer_html": (
                        '<div class="answer-key"><p>C</p></div>'
                        '<div class="answer-solution">'
                        '<p>解：第三角为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>180</mn><mo>°</mo><mo>−</mo><mn>58</mn><mo>°</mo><mo>−</mo><mn>62</mn><mo>°</mo><mo>=</mo><mn>60</mn><mo>°</mo></mrow></math>.</p>'
                        '<p>故选 C.</p></div>'
                    ),
                    "scope_conclusions": [{"scope": "整题", "conclusion": "C", "unit": "", "conditions": "", "self_check": "58+62+60=180"}],
                    "self_check": {"verified": True, "method": "angle_sum"},
                },
                {
                    "qid": q2["qid"],
                    "source_key": q2["source_key"],
                    "answer_html": (
                        '<div class="answer-key"><p><math xmlns="http://www.w3.org/1998/Math/MathML">'
                        '<mrow><mfrac><mrow><mn>1</mn></mrow><mrow><mn>2</mn></mrow></mfrac></mrow></math>；'
                        '<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>0</mn></mrow></math></p></div>'
                        '<div class="answer-solution">'
                        '<p>解：在数轴上取 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>0</mn></mrow></math> 与 '
                        '<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>1</mn></mrow></math> 的中点即为点 '
                        '<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>A</mi></mrow></math>，故点 '
                        '<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>A</mi></mrow></math> 表示 '
                        '<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mfrac><mrow><mn>1</mn></mrow><mrow><mn>2</mn></mrow></mfrac></mrow></math>，原点表示 '
                        '<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>0</mn></mrow></math>.</p>'
                        f'<div class="answer-figure"><!--TIKZ:{q2_stem}--></div></div>'
                    ),
                    "scope_conclusions": [{"scope": "整题", "conclusion": "1/2；0", "unit": "", "conditions": "", "self_check": "midpoint"}],
                    "self_check": {"verified": True, "method": "number_line"},
                },
                {
                    "qid": q3["qid"],
                    "source_key": q3["source_key"],
                    "answer_html": (
                        '<div class="answer-solution">'
                        '<p>解：原式 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>=</mo><mi>x</mi><mo>(</mo><msup><mi>x</mi><mn>2</mn></msup><mo>−</mo><mn>2</mn><mi>x</mi><mi>y</mi><mo>+</mo><msup><mi>y</mi><mn>2</mn></msup><mo>)</mo></mrow></math></p>'
                        '<p class="calc-step"><math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>=</mo><mi>x</mi><msup><mrow><mo>(</mo><mi>x</mi><mo>−</mo><mi>y</mi><mo>)</mo></mrow><mn>2</mn></msup></mrow></math>.</p>'
                        '</div>'
                    ),
                    "scope_conclusions": [{"scope": "整题", "conclusion": "x(x-y)^2", "unit": "", "conditions": "", "self_check": "expand_back"}],
                    "self_check": {"verified": True, "method": "expand_verify"},
                },
            ],
            "figure_specs": [
                {
                    "qid": q2["qid"],
                    "stem": q2_stem,
                    "slot": q2_stem,
                    "scope": "整题",
                    "kind": "coordinate",
                    "description": "数轴标出0、A(1/2)与1",
                    "role": "diagram",
                    "complexity": "simple",
                }
            ],
        }
        (replay_dir / "solve").mkdir(parents=True, exist_ok=True)
        (replay_dir / "solve" / f"{bid}.json").write_text(json.dumps(solve_reply, ensure_ascii=False, indent=2), encoding="utf-8")

        # 1st run -> freezes blind solve, passes deterministic compare on Q1 & Q2, pauses at WAIT_TEX (exit 20).
        with self.assertRaises(rpv.PipelineHalt) as ctx_tex:
            rpv.cmd_run(batch_dir=bdir, provider="replay", replay_dir=replay_dir, local_compare_only=True)
        self.assertEqual(ctx_tex.exception.exit_code, 20)
        self.assertEqual(ctx_tex.exception.state, "WAIT_TEX")

        # Confirm deterministic compare marked Q1 (C==C) and Q2 (1/2;0 == 0.5;0) as reference_agrees, Q3 as self_checked!
        verdicts = json.loads((bdir / "private/compare_verdicts.json").read_text(encoding="utf-8"))
        self.assertEqual(verdicts[q1["source_key"]]["verification"], "reference_agrees")
        self.assertEqual(verdicts[q2["source_key"]]["verification"], "reference_agrees")
        self.assertEqual(verdicts[q3["source_key"]]["verification"], "self_checked")

        # Drop REAL TikZ .tex source -> compile via REAL XeLaTeX + dvisvgm + trim + SVGO + 300 dpi mutool -> pauses at WAIT_VISUAL (exit 20)!
        (bdir / "tikz/src" / f"{q2_stem}.tex").write_text(REAL_MINIMAL_TIKZ_TEX, encoding="utf-8")
        with self.assertRaises(rpv.PipelineHalt) as ctx_vis:
            rpv.cmd_run(batch_dir=bdir, provider="replay", replay_dir=replay_dir, local_compare_only=True)
        self.assertEqual(ctx_vis.exception.exit_code, 20)
        self.assertEqual(ctx_vis.exception.state, "WAIT_VISUAL")

        comp_recs = json.loads((bdir / "tikz/compiled_records.json").read_text(encoding="utf-8"))
        self.assertIn(q2_stem, comp_recs)
        self.assertTrue(Path(comp_recs[q2_stem]["proof_png"]).is_file())
        self.assertEqual(comp_recs[q2_stem]["dpi"], 300)

        # Approve figure via approve-figures.
        patch_p = root / "approve_q2.json"
        patch_p.write_text(
            json.dumps(
                {
                    "version": 1,
                    "run_id": manifest["run_id"],
                    "reviews": [
                        {
                            "figure_id": q2_stem,
                            "review_key": comp_recs[q2_stem]["review_key"],
                            "decision": "approved",
                            "reviewer": "smoke-qa",
                            "at": "2026-12-16T04:10:00Z",
                            "notes": "Real XeLaTeX/dvisvgm 300dpi proof verified",
                        }
                    ],
                },
                ensure_ascii=False,
                indent=2,
            ),
            encoding="utf-8",
        )
        app_res = rpv.cmd_approve_figures(batch_dir=bdir, review_path=patch_p)
        self.assertTrue(app_res["all_approved"])

        # Prepare valid dynamic classification replay for cls_001.
        cls_reply = {
            "batch_id": "cls_001",
            "entries": [
                {
                    "qid": q1["qid"],
                    "source_key": q1["source_key"],
                    "domain": "geometry",
                    "curriculum_nodes": ["pep:8a:13.3"],
                    "status": "usable",
                    "reasons": [],
                    "parts": [
                        {
                            "scope": "整题",
                            "goal": "find_angle",
                            "model_id": "angle_chasing",
                            "secondary_models": [],
                            "solution_summary": "直接用三角形内角和180°减两已知角求第三角。",
                            "anchors": [],
                            "variants": [],
                            "taxonomy_intents": ["angle_property"],
                        }
                    ],
                },
                {
                    "qid": q2["qid"],
                    "source_key": q2["source_key"],
                    "domain": "algebra",
                    "curriculum_nodes": ["pep:7a:1.2"],
                    "status": "usable",
                    "reasons": [],
                    "parts": [
                        {
                            "scope": "整题",
                            "goal": "coordinate",
                            "model_id": "composite_unassigned",
                            "secondary_models": [],
                            "solution_summary": "在数轴上取0与1中点确定1/2位置并读出对应有理数。",
                            "anchors": [],
                            "variants": [],
                            "taxonomy_intents": [],
                        }
                    ],
                },
                {
                    "qid": q3["qid"],
                    "source_key": q3["source_key"],
                    "domain": "algebra",
                    "curriculum_nodes": ["pep:8a:17.2"],
                    "status": "usable",
                    "reasons": [],
                    "parts": [
                        {
                            "scope": "整题",
                            "goal": "factor",
                            "model_id": "factorization_multi_step",
                            "secondary_models": [],
                            "solution_summary": "先提公因式x，再对括号内三项式应用完全平方公式分解。",
                            "anchors": [],
                            "variants": [],
                            "taxonomy_intents": [],
                        }
                    ],
                },
            ],
        }
        (replay_dir / "classify").mkdir(parents=True, exist_ok=True)
        (replay_dir / "classify/cls_001.json").write_text(json.dumps(cls_reply, ensure_ascii=False, indent=2), encoding="utf-8")

        # Resume through READY (0 style warnings) -> CLASSIFY -> IMPORT_PROFILES -> RECALL!
        b0_state = ps.read_all_questions_and_enrichment(Path(manifest["b0"]))
        baseline_usable = sum(1 for r in b0_state["profiles_by_key"].values() if r.get("state") == "usable")
        manifest = rpv.cmd_run(
            batch_dir=bdir,
            provider="replay",
            replay_dir=replay_dir,
            local_compare_only=True,
            until_stage="RECALL",
        )
        self.assertEqual(manifest["stages"]["ready"]["style_warning_counts"], {})
        self.assertEqual(manifest["stages"]["import_profiles"]["imports"][1]["applied"], 0)
        # All-new package skips redundant B0 baseline candidates!
        self.assertFalse((bdir / "private/candidates_baseline_t0.json").exists())
        recall_counts = manifest["stages"]["recall"]["counts"]
        self.assertEqual(recall_counts["corpus_usable_U"], baseline_usable + 3)
        self.assertEqual(recall_counts["eligible_N"], 3)
        self.assertGreater(recall_counts["NO_candidates"], 0)

        # Generate synthetic edge replays for Plan A (bidirectional mutual) -> run MIRROR -> Plan B -> PUBLISH!
        from package_edges import prepare_bidirectional_plan

        w = Path(manifest["w"])
        cand_doc = json.loads((bdir / "private/candidates_full.json").read_text(encoding="utf-8"))
        edge_plan = json.loads((bdir / "private/edge_plan.json").read_text(encoding="utf-8"))
        bidir_plan = prepare_bidirectional_plan(edge_plan)
        ws_state = ps.read_all_questions_and_enrichment(w)
        live_profiles = {sk: {**rec["profile"], "status": rec["state"]} for sk, rec in ws_state["profiles_by_key"].items()}
        docs_by_key = {d["source_key"]: d for d in cand_doc["documents"]}

        _write_synthetic_edge_replays(
            batch_dir=bdir,
            replay_dir=replay_dir,
            stage_name="edges_a",
            planned_items=bidir_plan["plan_a_items"],
            docs_by_key=docs_by_key,
            questions_by_key=ws_state["questions_by_key"],
            drafts_by_key=ws_state["drafts_by_key"],
            profiles_by_key=live_profiles,
        )
        manifest = rpv.cmd_run(
            batch_dir=bdir,
            provider="replay",
            replay_dir=replay_dir,
            local_compare_only=True,
            until_stage="MIRROR",
            judged_at="2026-12-16",
        )
        mirror_doc = json.loads((bdir / "private/mirror_audit.json").read_text(encoding="utf-8"))
        _write_synthetic_edge_replays(
            batch_dir=bdir,
            replay_dir=replay_dir,
            stage_name="edges_b",
            planned_items=mirror_doc["remaining_plan_b"],
            docs_by_key=docs_by_key,
            questions_by_key=ws_state["questions_by_key"],
            drafts_by_key=ws_state["drafts_by_key"],
            profiles_by_key=live_profiles,
        )
        manifest = rpv.cmd_run(
            batch_dir=bdir,
            provider="replay",
            replay_dir=replay_dir,
            local_compare_only=True,
            judged_at="2026-12-16",
        )
        self.assertEqual(manifest["state"], "PUBLISHED")
        self.assertTrue(rpv.cmd_verify(batch_dir=bdir)["ok"])

        # --- Update v2 check: Q1 answer-only change, Q2 stem change, Q3 unchanged ---
        zip_v2 = _build_mini_v3_zip(
            exe=self.exe,
            stage_dir=root / "zips",
            output_zip=root / "zips/smoke_pkg_v2.zip",
            revision=2,
            q1_answer_html="<p>D</p>",
            q2_stem_extra="（修订说明）",
        )
        # Clone W as clean base (remove marker first on a separate copy so it acts as a base DB).
        base_v2 = root / "base_after_v1"
        shutil.copytree(w, base_v2)
        (base_v2 / ps.CLONE_MARKER_NAME).unlink()

        bdir_v2 = root / "batch_v2"
        m2 = rpv.cmd_plan(
            mode="package",
            batch_dir=bdir_v2,
            base_data_dir=base_v2,
            zip_path=zip_v2,
            exe_path=self.exe,
            allow_stale_exe=self.allow_stale,
        )
        self.assertEqual(m2["course_reconciled_counts"]["new"], 0)
        self.assertEqual(m2["course_reconciled_counts"]["content_changed"], 1)
        self.assertEqual(m2["course_reconciled_counts"]["answer_only_refresh"], 1)
        self.assertEqual(m2["course_reconciled_counts"]["unchanged_skip"], 1)

        # --- Empty DB cross-portability check (content binding + internal vs full edges) ---
        empty_ws = root / "empty_receiving_ws"
        empty_ws.mkdir(parents=True)
        res_imp = subprocess.run(
            [str(self.exe), "course", "import", str(zip_v1.resolve()), "--data-dir", str(empty_ws.resolve())],
            capture_output=True,
            text=True,
            encoding="utf-8",
        )
        self.assertEqual(res_imp.returncode, 0, res_imp.stderr or res_imp.stdout)

        # 1. content-bound profile sidecar imports cleanly & idempotently into empty DB (even though local IDs/revs differ!).
        from common import native

        prof_sidecar = bdir / "publish/package_retrieval_v2.json"
        r1 = native("import", empty_ws, "--sidecar", prof_sidecar, exe=self.exe, tmp_dir=root / "tmp_empty")
        r2 = native("import", empty_ws, "--sidecar", prof_sidecar, exe=self.exe, tmp_dir=root / "tmp_empty")
        self.assertEqual(r1["applied"], 3)
        self.assertEqual(r2["applied"], 0)
        self.assertEqual(r2["unchanged"], 3)

        # 2. Full cross-bank edge file MUST fail on empty DB (missing external old endpoints!).
        full_edges = bdir / "publish/package_edges_v1.json"
        with self.assertRaises(ValueError):
            native("edges-import", empty_ws, "--sidecar", full_edges, exe=self.exe, tmp_dir=root / "tmp_empty")

        # 3. Internal edge subset MUST succeed idempotently on empty DB!
        int_edges = bdir / "publish/package_edges_internal_v1.json"
        e_r1 = native("edges-import", empty_ws, "--sidecar", int_edges, exe=self.exe, tmp_dir=root / "tmp_empty")
        e_r2 = native("edges-import", empty_ws, "--sidecar", int_edges, exe=self.exe, tmp_dir=root / "tmp_empty")
        self.assertEqual(e_r2["applied"], 0)
        self.assertEqual(e_r2["unchanged"], len(json.loads(int_edges.read_text(encoding="utf-8"))["entries"]))

        self.assertEqual(_sha256(BASE_WS / "bank.sqlite3"), self.source_sha_before)


if __name__ == "__main__":
    unittest.main(verbosity=2)
