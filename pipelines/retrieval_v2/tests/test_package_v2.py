"""Offline unit & Mock MCP tests for the general Retrieval V2 course-package pipeline.

All temporary files stay strictly on F: drive (never C: drive); never mutates dev-runtime DB.
"""
from __future__ import annotations

import gzip
import hashlib
import importlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import unittest

from PIL import Image

PIPE_DIR = Path(__file__).resolve().parents[1]
if str(PIPE_DIR) not in sys.path:
    sys.path.insert(0, str(PIPE_DIR))

SCRATCH_ROOT = PIPE_DIR.parents[1] / ".build/pkg_v2_unit_tests"


def tearDownModule() -> None:
    if SCRATCH_ROOT.exists():
        shutil.rmtree(SCRATCH_ROOT, ignore_errors=True)


def _fresh_dir(name: str) -> Path:
    d = SCRATCH_ROOT / name
    if d.exists():
        shutil.rmtree(d)
    d.mkdir(parents=True, exist_ok=True)
    return d


class TestCommonZeroImportSideEffect(unittest.TestCase):
    def test_import_common_and_new_modules_creates_nothing(self) -> None:
        fake_root = SCRATCH_ROOT / "should_not_exist_legacy_root"
        if fake_root.exists():
            shutil.rmtree(fake_root)
        env = dict(os.environ)
        env["RETRIEVAL_V2_ROOT"] = str(fake_root)
        env["PYTHONDONTWRITEBYTECODE"] = "1"
        code = (
            "import sys; sys.path.insert(0, r'" + str(PIPE_DIR) + "');"
            "import common, package_store, package_content, package_edges, web_runner, run_package_v2;"
            "print('IMPORT_OK')"
        )
        res = subprocess.run([sys.executable, "-B", "-c", code], env=env, capture_output=True, text=True, check=True)
        self.assertIn("IMPORT_OK", res.stdout)
        self.assertFalse(fake_root.exists(), "Importing package_v2 modules must NEVER create legacy RETRIEVAL_V2_ROOT")

    def test_non_legacy_lock_does_not_create_legacy_tmp(self) -> None:
        import common

        d = _fresh_dir("lock_no_legacy")
        lk = d / "batch.lock"
        with common.lock(lk, legacy_init=False, metadata={"k": "v"}):
            self.assertTrue(lk.is_file())
            meta = json.loads(lk.read_text(encoding="utf-8"))
            self.assertEqual(meta["k"], "v")
        self.assertFalse(lk.exists())


class TestPackageStoreSafetyAndChunking(unittest.TestCase):
    def test_reject_overlapping_and_unmarked_paths(self) -> None:
        import package_store as ps

        d = _fresh_dir("store_isolation")
        base = d / "base"
        base.mkdir()
        with sqlite3.connect(base / "bank.sqlite3") as db:
            db.execute("CREATE TABLE questions(id INTEGER PRIMARY KEY, source_key TEXT UNIQUE, payload TEXT)")
            db.commit()

        # Same path, child path, parent path all rejected.
        with self.assertRaises(ps.StoreError):
            ps.assert_isolated_paths(base, base)
        with self.assertRaises(ps.StoreError):
            ps.assert_isolated_paths(base, base / "nested_batch")
        with self.assertRaises(ps.StoreError):
            ps.assert_isolated_paths(base, d)

        # Unmarked workspace rejected for write mutation.
        unmarked = d / "unmarked_ws"
        unmarked.mkdir()
        with self.assertRaises(ps.StoreError):
            ps.assert_marked_writable_ws(unmarked)

        # Separate batch_dir passes.
        ok_b, ok_d = ps.assert_isolated_paths(base, d / "isolated_batch")
        self.assertNotEqual(ok_b, ok_d)

    def test_utf16_chunking_edge_cases(self) -> None:
        import package_store as ps

        # Empty input -> empty chunks (no-op, never full bank).
        self.assertEqual(ps.chunk_ids_for_argv([], prefix_argv=["app.exe", "retrieval", "export"]), [])

        # Duplicate / non-positive / bool rejected.
        with self.assertRaises(ValueError):
            ps.chunk_ids_for_argv([1, 1], prefix_argv=["app.exe"])
        with self.assertRaises(ValueError):
            ps.chunk_ids_for_argv([0], prefix_argv=["app.exe"])
        with self.assertRaises(ValueError):
            ps.chunk_ids_for_argv([True], prefix_argv=["app.exe"])  # type: ignore[list-item]

        # Tight UTF-16 budget splits cleanly, preserves order, handles spaces, non-BMP emoji, and 19-digit IDs.
        ids = [9_000_000_000_000_000_000 + i for i in range(15)]
        prefix = ["C:\\Program Files\\🧪 Path\\feichang-math.exe", "retrieval", "export", "--data-dir", "F:\\a b\\ws"]
        suffix = ["--output", "F:\\a b\\out.json"]
        chunks = ps.chunk_ids_for_argv(ids, prefix_argv=prefix, suffix_argv=suffix, budget_units=260, max_per_chunk=10)
        self.assertGreater(len(chunks), 1)
        flat = [x for ch in chunks for x in ch]
        self.assertEqual(flat, ids)
        for ch in chunks:
            units = ps.utf16_cmdline_units([*prefix, "--ids", ",".join(map(str, ch)), *suffix])
            self.assertLessEqual(units, 260)

    def test_gzip_solution_draft_decoder(self) -> None:
        import package_store as ps

        sample = {"source_key": "k1", "state": "pending", "draft": {"html": "<p>ok</p>"}}
        raw_gz = gzip.compress(json.dumps(sample).encode("utf-8"))
        self.assertEqual(ps.decode_solution_draft_blob(raw_gz), sample)

        # Reject bogus binary header.
        with self.assertRaises(ps.StoreError):
            ps.decode_solution_draft_blob(b"\x00\x01\x02\x03bad")


class TestWebRunnerMockMCP(unittest.TestCase):
    def _make_job(self, root: Path, jid: str = "pkg_001_text") -> tuple:
        from common import digest
        from web_runner import TransportJob

        f = root / "public/q.md"
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text("# Q1", encoding="utf-8")
        job = TransportJob(
            job_id=jid,
            stage="solve",
            input_sha256="abc123",
            model="gemini-neon-task",
            prompt="solve it",
            files=[{"path": str(f.resolve()), "sha256": digest(f)}],
        )
        return job, f

    def test_blocked_at_list_run_and_poll_stops_with_zero_further_calls(self) -> None:
        from web_runner import TransportBlockedError, WebGeminiTransport

        for trigger_tool in ("gemini_list_task_models", "gemini_run_task", "gemini_task_result"):
            d = _fresh_dir(f"mock_blocked_{trigger_tool}")
            job, _ = self._make_job(d)
            calls: list[str] = []

            def fake_call(tool: str, args: dict) -> dict:
                calls.append(tool)
                if tool == trigger_tool:
                    return {"status": "failed", "blocked": True, "error": {"blocked": True, "message": "429/challenge"}}
                if tool == "gemini_list_task_models":
                    return {"models": ["gemini-neon-task"]}
                if tool == "gemini_run_task":
                    return {"status": "queued", "task_id": "t_999"}
                return {"status": "succeeded", "text": '{"ok": true}'}

            wt = WebGeminiTransport(lock_path=d / "g.lock", min_pace_seconds=0.0, tool_caller=fake_call)
            with self.assertRaises(TransportBlockedError) as ctx:
                wt.run_jobs([job], jobs_root=d / "jobs", allowed_roots=[d / "public"])
            self.assertEqual(ctx.exception.exit_code, 10)
            # Zero calls after the blocked tool!
            self.assertEqual(calls[-1], trigger_tool)
            self.assertEqual(calls.count(trigger_tool), 1)

    def test_pending_task_resume_polls_same_id_and_sentinel_blocks_private_leak(self) -> None:
        from common import digest
        from web_runner import TransportJob, TransportSubmissionUncertainError, WebGeminiTransport

        d = _fresh_dir("mock_pending_and_sentinel")
        job, _ = self._make_job(d)

        # Sentinel test: private file must be rejected BEFORE any MCP call.
        priv = d / "private/reference_answers_sealed.json"
        priv.parent.mkdir(parents=True, exist_ok=True)
        priv.write_text("{}", encoding="utf-8")
        bad_job = TransportJob(
            job_id="leak_001",
            stage="solve",
            input_sha256="bad",
            model="gemini-neon-task",
            prompt="p",
            files=[{"path": str(priv.resolve()), "sha256": digest(priv)}],
        )
        calls: list[tuple[str, dict]] = []

        def fake_call(tool: str, args: dict) -> dict:
            calls.append((tool, args))
            if tool == "gemini_list_task_models":
                return {"models": ["gemini-neon-task"]}
            if tool == "gemini_task_result":
                return {"status": "succeeded", "task_id": args["task_id"], "text": '```json\n{"ok": 1}\n```'}
            raise AssertionError(f"Should not submit when pending task exists: {tool}")

        wt = WebGeminiTransport(lock_path=d / "g.lock", min_pace_seconds=0.0, tool_caller=fake_call)
        with self.assertRaises(ValueError):
            wt.run_jobs(
                [bad_job],
                jobs_root=d / "jobs",
                allowed_roots=[d / "public"],
                forbidden_substrings=["private", "reference_answers_sealed"],
            )
        # Only preflight ran; gemini_run_task was NEVER called.
        self.assertFalse(any(t == "gemini_run_task" for t, _ in calls))

        # Pending resume test: write pending_task.json and verify ONLY gemini_task_result is called with SAME task_id.
        calls.clear()
        jdir = d / "jobs/solve/pkg_001_text"
        jdir.mkdir(parents=True, exist_ok=True)
        (jdir / "pending_task.json").write_text(
            json.dumps({"job_id": job.job_id, "stage": "solve", "attempt": 1, "input_sha256": job.input_sha256, "task_id": "tid_saved_77"}),
            encoding="utf-8",
        )
        out = wt.run_jobs([job], jobs_root=d / "jobs", allowed_roots=[d / "public"])
        self.assertEqual(out[job.job_id], {"ok": 1})
        self.assertEqual([t for t, _ in calls], ["gemini_list_task_models", "gemini_task_result"])
        self.assertEqual(calls[1][1]["task_id"], "tid_saved_77")

        # Unresolved submitting.json without task_id -> refuses blind double-submit.
        d2 = _fresh_dir("mock_submitting_uncertain")
        job2, _ = self._make_job(d2, jid="pkg_002")
        jdir2 = d2 / "jobs/solve/pkg_002"
        jdir2.mkdir(parents=True, exist_ok=True)
        (jdir2 / "submitting.json").write_text(json.dumps({"job_id": "pkg_002"}), encoding="utf-8")
        wt2 = WebGeminiTransport(lock_path=d2 / "g.lock", min_pace_seconds=0.0, tool_caller=fake_call)
        with self.assertRaises(TransportSubmissionUncertainError):
            wt2.run_jobs([job2], jobs_root=d2 / "jobs", allowed_roots=[d2 / "public"])


class TestAnswersCompareAndClassifyStrict(unittest.TestCase):
    def test_strict_entries_for_guards(self) -> None:
        from answers import strict_entries_for

        batch = {
            "batch_id": "pkg_001_text",
            "questions": [
                {"qid": 10, "source_key": "course:demo:q10", "scopes_hint": ["第（1）问", "第（2）问"], "need_draw": True},
            ],
        }
        valid_out = {
            "batch_id": "pkg_001_text",
            "answers": [
                {
                    "qid": 10,
                    "source_key": "course:demo:q10",
                    "answer_html": '<div class="answer-solution"><p>（1）作图如图。</p><div class="answer-figure"><!--TIKZ:q10_1--></div><p>（2）补图如下。</p><div class="answer-figure"><!--TIKZ:q10_2--></div></div>',
                    "scope_conclusions": [],
                    "self_check": {"verified": True},
                }
            ],
            "figure_specs": [
                {"qid": 10, "stem": "q10_1", "slot": "q10_1", "scope": "第（1）问", "kind": "construction", "description": "作图1", "role": "diagram", "complexity": "standard"},
                {"qid": 10, "stem": "q10_2", "slot": "q10_2", "scope": "第（2）问", "kind": "grid", "description": "网格2", "role": "composite", "complexity": "complex", "panel_grid": {"rows": 1, "columns": 2}},
            ],
        }
        rows, figs = strict_entries_for(batch, valid_out)
        self.assertEqual(len(rows), 1)
        self.assertEqual([f["stem"] for f in figs], ["q10_1", "q10_2"])

        # Reject remote override of origin/verification/status.
        bad_override = json.loads(json.dumps(valid_out))
        bad_override["answers"][0]["origin"] = "blind_solve"
        with self.assertRaises(ValueError):
            strict_entries_for(batch, bad_override)

        # Reject handwritten <svg>.
        bad_svg = json.loads(json.dumps(valid_out))
        bad_svg["answers"][0]["answer_html"] = '<div class="answer-solution"><svg viewBox="0 0 10 10"></svg></div>'
        bad_svg["figure_specs"] = []
        with self.assertRaises(ValueError):
            strict_entries_for(batch, bad_svg)

        # Reject Windows case-insensitive stem collision.
        bad_ci = json.loads(json.dumps(valid_out))
        bad_ci["answers"][0]["answer_html"] = "<!--TIKZ:q10_A--><!--TIKZ:q10_a-->"
        bad_ci["figure_specs"][0]["stem"] = bad_ci["figure_specs"][0]["slot"] = "q10_A"
        bad_ci["figure_specs"][1]["stem"] = bad_ci["figure_specs"][1]["slot"] = "q10_a"
        with self.assertRaises(ValueError):
            strict_entries_for(batch, bad_ci)

        # Reject composite without panel_grid.
        bad_comp = json.loads(json.dumps(valid_out))
        del bad_comp["figure_specs"][1]["panel_grid"]
        with self.assertRaises(ValueError):
            strict_entries_for(batch, bad_comp)

    def test_compare_question_reference_table_driven(self) -> None:
        from package_content import compare_question_reference

        # 1. Single choice agree / conflict / self-inconsistency
        c_ok = compare_question_reference(
            question_type="选择题",
            stem_text="下列说法正确的是（）",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>C</p></div><div class="answer-solution"><p>故选 C.</p></div>',
            reference_answer_html="<p>C</p>",
        )
        self.assertEqual(c_ok["scope_verdicts"]["整题"]["verdict"], "agree")

        c_bad = compare_question_reference(
            question_type="选择题",
            stem_text="下列说法正确的是（）",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>C</p></div><div class="answer-solution"><p>故选 D.</p></div>',
            reference_answer_html="<p>C</p>",
        )
        self.assertEqual(c_bad["scope_verdicts"]["整题"]["verdict"], "conflict")

        # 2. Explicit multi-choice
        mc_ok = compare_question_reference(
            question_type="选择题",
            stem_text="（多选）下列正确的是（）",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>A、C</p></div><div class="answer-solution"><p>故选 AC.</p></div>',
            reference_answer_html="<p>C, A</p>",
        )
        self.assertEqual(mc_ok["scope_verdicts"]["整题"]["verdict"], "agree")

        # 3. Ordered blanks + exact rational + -0 normalization
        f_ok = compare_question_reference(
            question_type="填空题",
            stem_text="第一空____，第二空____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p><math xmlns="http://www.w3.org/1998/Math/MathML"><mfrac><mn>1</mn><mn>2</mn></mfrac></math>；-0.0</p></div>',
            reference_answer_html="<p>0.5；0</p>",
            stem_blank_count=2,
        )
        self.assertEqual(f_ok["scope_verdicts"]["整题"]["verdict"], "agree")

        # Swapped ordered blanks -> conflict
        f_swap = compare_question_reference(
            question_type="填空题",
            stem_text="第一空____，第二空____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>0；0.5</p></div>',
            reference_answer_html="<p>0.5；0</p>",
            stem_blank_count=2,
        )
        self.assertEqual(f_swap["scope_verdicts"]["整题"]["verdict"], "conflict")

        # 4. Unordered '或' set + unit synonyms
        or_ok = compare_question_reference(
            question_type="填空题",
            stem_text="等腰三角形底角为____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>50° 或 80°</p></div>',
            reference_answer_html="<p>80度 或 50度</p>",
        )
        self.assertEqual(or_ok["scope_verdicts"]["整题"]["verdict"], "agree")

        # Unit mismatch -> conflict; missing unit one side -> uncertain
        u_bad = compare_question_reference(
            question_type="填空题",
            stem_text="长为____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>6 cm</p></div>',
            reference_answer_html="<p>6 m</p>",
        )
        self.assertEqual(u_bad["scope_verdicts"]["整题"]["verdict"], "conflict")

        u_unc = compare_question_reference(
            question_type="填空题",
            stem_text="长为____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>6 cm</p></div>',
            reference_answer_html="<p>6</p>",
        )
        self.assertEqual(u_unc["scope_verdicts"]["整题"]["verdict"], "uncertain")

        # 5. Zero-eval exact SymPy symbolic comparison (radicals, factorization, coordinates, equations, fail-closed guards)
        rad_ok = compare_question_reference(
            question_type="填空题",
            stem_text="结果为____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>2√3</p></div>',
            reference_answer_html="<p>2√3</p>",
        )
        self.assertEqual(rad_ok["scope_verdicts"]["整题"]["verdict"], "agree")

        rad_conflict = compare_question_reference(
            question_type="填空题",
            stem_text="结果为____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>2√3</p></div>',
            reference_answer_html="<p>3√2</p>",
        )
        self.assertEqual(rad_conflict["scope_verdicts"]["整题"]["verdict"], "conflict")

        # Unsimplified radical on simplify stem -> fail-closed uncertain
        rad_unsimp = compare_question_reference(
            question_type="填空题",
            stem_text="化简结果为____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>√12</p></div>',
            reference_answer_html="<p>2√3</p>",
        )
        self.assertEqual(rad_unsimp["scope_verdicts"]["整题"]["verdict"], "uncertain")

        # Factorization form guard: factored agrees with reordered factors, unfactored fails closed to uncertain
        fac_ok = compare_question_reference(
            question_type="填空题",
            stem_text="因式分解：x²-1=____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>(x+1)(x-1)</p></div>',
            reference_answer_html="<p>(x-1)(x+1)</p>",
        )
        self.assertEqual(fac_ok["scope_verdicts"]["整题"]["verdict"], "agree")

        fac_unfactored = compare_question_reference(
            question_type="填空题",
            stem_text="因式分解：x²-1=____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>x²-1</p></div>',
            reference_answer_html="<p>(x-1)(x+1)</p>",
        )
        self.assertEqual(fac_unfactored["scope_verdicts"]["整题"]["verdict"], "uncertain")

        # Prose / conditional -> ALWAYS fail-closed uncertain
        prose_unc = compare_question_reference(
            question_type="填空题",
            stem_text="结果为____",
            scopes=["整题"],
            blind_answer_html='<div class="answer-key"><p>当 x>0 时为 2√3</p></div>',
            reference_answer_html="<p>当 x>0 时为 2√3</p>",
        )
        self.assertEqual(prose_unc["scope_verdicts"]["整题"]["verdict"], "uncertain")

    def test_verdict_reduction_and_strict_classification_hydration(self) -> None:
        from package_content import hydrate_and_validate_classification, reduce_question_verdict

        # Uncertain maps to needs_review (NOT abstained).
        v_unc = reduce_question_verdict(
            scopes=["整题"],
            has_reference=True,
            covered_verdicts={"整题": {"verdict": "uncertain", "basis": "根式待核"}},
            self_check_ok=True,
        )
        self.assertEqual(v_unc["max_status"], "needs_review")
        self.assertEqual(v_unc["verification"], "uncertain")

        # Insufficient condition -> abstained.
        v_abs = reduce_question_verdict(
            scopes=["整题"],
            has_reference=False,
            covered_verdicts={},
            self_check_ok=False,
            insufficient_condition_reason="题干缺失关键边长",
        )
        self.assertEqual(v_abs["max_status"], "abstained")

        # Partial reference coverage -> explicit denominator in provenance.
        v_part = reduce_question_verdict(
            scopes=["第（1）问", "第（2）问"],
            has_reference=True,
            covered_verdicts={"第（1）问": {"verdict": "agree", "basis": "一致"}},
            self_check_ok=True,
        )
        self.assertEqual(v_part["max_status"], "usable")
        self.assertIn("参考覆盖1/2", v_part["provenance_summary"])

        # Classification hydration rejects unknown curriculum_node, missing taxonomy_intents, multi-part collapse, and status upgrade.
        exp = {
            1: {
                "id": 1,
                "source_key": "k1",
                "expected_revision": 1,
                "profile_revision": 1,
                "content_digest": "a" * 64,
                "asset_hashes": {},
                "answer_digest": "b" * 64,
                "pages": [{"html": "<p>（1）求长；（2）求角。</p>"}],
            }
        }
        ready = {"k1": {"qid": 1, "source_key": "k1", "answer_html": "<div class='answer-solution'><p>解：...</p></div>"}}
        base_entry = {
            "qid": 1,
            "source_key": "k1",
            "domain": "geometry",
            "curriculum_nodes": ["pep:8a:ch14:sec14_2"],
            "status": "usable",
            "reasons": [],
            "parts": [
                {"scope": "第（1）问", "goal": "find_length", "model_id": "folding_pythagoras", "secondary_models": [], "solution_summary": "由折叠保距与勾股定理求边。", "anchors": [], "variants": [], "taxonomy_intents": ["congruence_test"]},
                {"scope": "第（2）问", "goal": "find_angle", "model_id": "folding_pythagoras", "secondary_models": [], "solution_summary": "由全等对应角相等求角。", "anchors": [], "variants": [], "taxonomy_intents": ["angle_property"]},
            ],
        }
        # Unknown curriculum node rejected (no silent filter).
        with self.assertRaises(ValueError):
            hydrate_and_validate_classification(
                raw_entries=[{**base_entry, "curriculum_nodes": ["pep:fake:node"]}],
                ready_by_key=ready,
                exp_by_id=exp,
                verdicts_by_key={"k1": v_part},
                valid_curriculum_ids={"pep:8a:ch14:sec14_2"},
            )
        # Missing taxonomy_intents rejected.
        bad_ti = json.loads(json.dumps(base_entry))
        del bad_ti["parts"][0]["taxonomy_intents"]
        with self.assertRaises(ValueError):
            hydrate_and_validate_classification(
                raw_entries=[bad_ti],
                ready_by_key=ready,
                exp_by_id=exp,
                verdicts_by_key={"k1": v_part},
                valid_curriculum_ids={"pep:8a:ch14:sec14_2"},
            )
        # Collapsing multi-part usable question into "整题" rejected.
        bad_collapse = json.loads(json.dumps(base_entry))
        bad_collapse["parts"] = [{**bad_collapse["parts"][0], "scope": "整题"}]
        with self.assertRaises(ValueError):
            hydrate_and_validate_classification(
                raw_entries=[bad_collapse],
                ready_by_key=ready,
                exp_by_id=exp,
                verdicts_by_key={"k1": v_part},
                valid_curriculum_ids={"pep:8a:ch14:sec14_2"},
            )
        # Verdict max_status='needs_review' caps classifier status='usable'.
        sc = hydrate_and_validate_classification(
            raw_entries=[base_entry],
            ready_by_key=ready,
            exp_by_id=exp,
            verdicts_by_key={"k1": v_unc},
            valid_curriculum_ids={"pep:8a:ch14:sec14_2"},
        )
        self.assertEqual(sc["entries"][0]["status"], "needs_review")


class TestFigures20Reject2Keep18(unittest.TestCase):
    def test_per_figure_approval_and_tamper_detection(self) -> None:
        m02b = importlib.import_module("02b_prepare_tikz_groups")
        m02c = importlib.import_module("02c_embed_wave_tikz")
        from common import digest
        from tikz_svg_flattener import flatten_tikz_svg

        d = _fresh_dir("figs_20_reject_2")
        ws = d / "ws"
        (ws / "assets").mkdir(parents=True)
        run_id = "pkg_test_20"

        # 20 figures: Q1 has 2 slots (including 1 composite 1x2), Q2..Q19 have 1 slot each.
        needed = []
        answers = []
        exp = {}
        for i in range(1, 20):
            if i == 1:
                sp1 = {"qid": 1, "stem": "q1_1", "slot": "q1_1", "scope": "第（1）问", "kind": "construction", "description": "图1", "role": "diagram", "complexity": "standard"}
                sp2 = {"qid": 1, "stem": "q1_2", "slot": "q1_2", "scope": "第（2）问", "kind": "grid", "description": "组合图2", "role": "composite", "complexity": "complex", "panel_grid": {"rows": 1, "columns": 2}}
                html = '<div class="answer-solution"><p>（1）</p><!--TIKZ:q1_1--><p>（2）</p><!--TIKZ:q1_2--></div>'
                for sp in (sp1, sp2):
                    needed.append({"figure_id": sp["stem"], "qid": 1, "source_key": "k1", "stem": sp["stem"], "slot": sp["slot"], "scope": sp["scope"], "figure_specs": [sp]})
            else:
                sp = {"qid": i, "stem": f"q{i}", "slot": f"q{i}", "scope": "整题", "kind": "auxiliary", "description": f"图{i}", "role": "diagram", "complexity": "simple"}
                html = f'<div class="answer-solution"><p>解：</p><!--TIKZ:q{i}--></div>'
                needed.append({"figure_id": sp["stem"], "qid": i, "source_key": f"k{i}", "stem": sp["stem"], "slot": sp["slot"], "scope": "整题", "figure_specs": [sp]})
            answers.append({"qid": i, "source_key": f"k{i}", "answer_html": html})
            exp[i] = {"id": i, "source_key": f"k{i}", "content_digest": f"{i:064x}", "asset_hashes": {}, "pages": [{"html": "<p>stem</p>"}]}

        tasks = m02b.prepare_groups(d, needed, {a["qid"]: a for a in answers}, exp, ws, strict_package=True)
        self.assertEqual(len(tasks), 20)

        # Missing .tex -> WAIT_TEX.
        res_wait = m02c.compile_package_figures(work_dir=d, figure_manifest=tasks, tmp_dir=d / "tmp")
        self.assertEqual(res_wait["status"], "wait_tex")
        self.assertEqual(len(res_wait["missing_tex"]), 20)

        # Write 20 .tex sources.
        for t in tasks:
            Path(t["tex_source_path"]).write_text(f"% tex for {t['stem']} v1\n", encoding="utf-8")

        compiled_stems: list[str] = []

        def fake_compiler(*, tex_path, stem, figure_spec, tikz_root, tmp_dir, renderer=None):
            tex_bytes = Path(tex_path).read_bytes()
            tex_sha = hashlib.sha256(tex_bytes).hexdigest()
            c_key = m02c.compute_compile_key(tex_sha256=tex_sha, dependency_hashes={}, toolchain_sha256="mock_tc_v1")
            cache_p = tikz_root / "cache" / f"{stem}.json"
            r_svg = tikz_root / "rendered" / f"{stem}.svg"
            f_svg = tikz_root / "flat" / f"{stem}.svg"
            p_png = tikz_root / "proof" / f"{stem}.png"
            if cache_p.is_file():
                cached = json.loads(cache_p.read_text(encoding="utf-8"))
                if cached["compile_key"] == c_key and r_svg.is_file() and f_svg.is_file() and p_png.is_file():
                    return {**cached, "cache_hit": True}
            compiled_stems.append(stem)
            for p in (r_svg, f_svg, p_png, cache_p):
                p.parent.mkdir(parents=True, exist_ok=True)
            svg_raw = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 60" width="100pt" height="60pt"><path d="M5 5 L95 55" stroke="black" fill="none"/></svg>'
            r_svg.write_text(svg_raw, encoding="utf-8")
            flat = flatten_tikz_svg(svg_raw, figure_spec=figure_spec)
            f_svg.write_text(flat, encoding="utf-8")
            # Encode tex hash byte into pixel color so revised .tex yields a new proof PNG SHA.
            color = (int(tex_sha[0:2], 16), int(tex_sha[2:4], 16), 200)
            Image.new("RGB", (60, 40), color).save(p_png, dpi=(300, 300))
            rec = {
                "stem": stem,
                "figure_id": stem,
                "compile_key": c_key,
                "tex_sha256": tex_sha,
                "pdf_sha256": tex_sha,
                "svg_sha256": digest(r_svg),
                "flat_sha256": digest(f_svg),
                "png_sha256": digest(p_png),
                "preview_png_sha256": "",
                "toolchain_sha256": "mock_tc_v1",
                "dependencies": {},
                "trim": {"trimmed": False},
                "dpi": 300,
                "rendered_svg": str(r_svg.resolve()),
                "flat_svg": str(f_svg.resolve()),
                "proof_png": str(p_png.resolve()),
                "preview_png": "",
                "cache_hit": False,
            }
            cache_p.write_text(json.dumps(rec), encoding="utf-8")
            return rec

        comp1 = m02c.compile_package_figures(work_dir=d, figure_manifest=tasks, tmp_dir=d / "tmp", compiler_fn=fake_compiler)
        self.assertEqual(len(compiled_stems), 20)
        recs1 = comp1["records"]

        # Approve 18 figures, mark q1_2 and q19 as redraw!
        patch1 = {
            "version": 1,
            "run_id": run_id,
            "reviews": [
                {
                    "figure_id": fid,
                    "review_key": recs1[fid]["review_key"],
                    "decision": "redraw" if fid in ("q1_2", "q19") else "approved",
                    "reviewer": "qa-reviewer",
                    "at": "2026-12-16T04:00:00Z",
                    "notes": "需调标注位置" if fid in ("q1_2", "q19") else "合格",
                }
                for fid in sorted(recs1)
            ],
        }
        m02c.apply_figure_approvals(work_dir=d, run_id=run_id, review_patch=patch1, figure_records=recs1)
        st1 = m02c.check_figure_approvals(work_dir=d, figure_records=recs1)
        self.assertFalse(st1["all_approved"])
        self.assertEqual(st1["approved_count"], 18)
        self.assertEqual(len(st1["redraw"]), 2)

        # Revise ONLY q1_2 and q19 .tex -> recompile -> ONLY those 2 recompile, 18 stay approved!
        compiled_stems.clear()
        (d / "tikz/src/q1_2.tex").write_text("% tex for q1_2 v2 fixed\n", encoding="utf-8")
        (d / "tikz/src/q19.tex").write_text("% tex for q19 v2 fixed\n", encoding="utf-8")
        comp2 = m02c.compile_package_figures(work_dir=d, figure_manifest=tasks, tmp_dir=d / "tmp", compiler_fn=fake_compiler)
        self.assertEqual(sorted(compiled_stems), ["q19", "q1_2"])
        recs2 = comp2["records"]

        st2 = m02c.check_figure_approvals(work_dir=d, figure_records=recs2)
        self.assertEqual(st2["approved_count"], 18)
        self.assertEqual(sorted(x["figure_id"] for x in st2["pending"]), ["q19", "q1_2"])

        # Reject stale review_key on revised q19.
        with self.assertRaises(ValueError):
            m02c.apply_figure_approvals(
                work_dir=d,
                run_id=run_id,
                review_patch={"version": 1, "run_id": run_id, "reviews": [{"figure_id": "q19", "review_key": recs1["q19"]["review_key"], "decision": "approved", "reviewer": "qa", "at": "2026-12-16T04:01:00Z", "notes": "ok"}]},
                figure_records=recs2,
            )

        # Approve ONLY the 2 revised figures with their new review_keys -> all 20 approved!
        patch2 = {
            "version": 1,
            "run_id": run_id,
            "reviews": [
                {"figure_id": fid, "review_key": recs2[fid]["review_key"], "decision": "approved", "reviewer": "qa-reviewer", "at": "2026-12-16T04:02:00Z", "notes": "重绘合格"}
                for fid in ("q1_2", "q19")
            ],
        }
        m02c.apply_figure_approvals(work_dir=d, run_id=run_id, review_patch=patch2, figure_records=recs2)
        st3 = m02c.check_figure_approvals(work_dir=d, figure_records=recs2)
        self.assertTrue(st3["all_approved"])
        self.assertEqual(st3["approved_count"], 20)

        # Tampering with an approved PNG must fail embed!
        png_path = Path(recs2["q1_1"]["proof_png"])
        orig_bytes = png_path.read_bytes()
        png_path.write_bytes(orig_bytes + b"TAMPER")
        with self.assertRaises(ValueError):
            m02c.embed_approved_package_figures(work_dir=d, answers=answers, figure_records=recs2, batch_outputs={})
        png_path.write_bytes(orig_bytes)

        # Clean embed succeeds and preserves composite panel attributes & dual-slot order.
        ready_rows, pngs_by_key = m02c.embed_approved_package_figures(
            work_dir=d, answers=answers, figure_records=recs2, batch_outputs={"b1": "h1"}
        )
        self.assertEqual(len(pngs_by_key["k1"]), 2)
        q1_html = ready_rows[0]["answer_html"]
        self.assertIn('data-print-role="composite"', q1_html)
        self.assertIn('data-print-panel-rows="1"', q1_html)
        self.assertIn('data-print-panel-columns="2"', q1_html)
        self.assertNotIn("<!--TIKZ:", q1_html)


class TestPackageEdgesAndConservativeMirror(unittest.TestCase):
    def _sample_profiles_and_docs(self):
        profiles = {
            "n1": {
                "source_key": "n1",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:8a:ch14:sec14_2"],
                "parts": [{"scope": "整题", "goal": "prove", "model_id": "congruence_direct", "secondary_models": []}],
            },
            "o1": {
                "source_key": "o1",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:8a:ch14:sec14_2"],
                "parts": [{"scope": "整题", "goal": "prove", "model_id": "congruence_direct", "secondary_models": []}],
            },
            "o_8b": {
                "source_key": "o_8b",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:8b:ch19:sec19_1"],
                "parts": [{"scope": "整题", "goal": "prove", "model_id": "congruence_direct", "secondary_models": []}],
            },
            "o_concept": {
                "source_key": "o_concept",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:8a:ch14:sec14_2"],
                "parts": [{"scope": "整题", "goal": "definition", "model_id": "congruence_direct", "secondary_models": []}],
            },
        }
        docs = {
            k: {"id": idx, "source_key": k, "content_digest": f"{idx:064x}", "asset_hashes": {}}
            for idx, k in enumerate(profiles, 1)
        }
        return profiles, docs

    def test_conservative_mirror_accepts_symmetric_and_rejects_directional(self) -> None:
        from package_edges import try_conservative_mirror

        profiles, docs = self._sample_profiles_and_docs()
        clean_rev = {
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
            "judged_at": "2026-12-16",
            "provenance": "test",
        }
        mirrored, code = try_conservative_mirror(reverse_edge=clean_rev, docs_by_key=docs, profiles_by_key=profiles)
        self.assertEqual(code, "mirrored_ok")
        assert mirrored is not None
        self.assertEqual((mirrored["source_key"], mirrored["target_key"]), ("o1", "n1"))
        self.assertTrue(mirrored["diff_zh"].startswith("本题：已知角平分线"))
        self.assertEqual(mirrored["judged_at"], "2026-12-16")

        # Reject related.
        m_rel, code_rel = try_conservative_mirror(reverse_edge={**clean_rev, "tier": "related"}, docs_by_key=docs, profiles_by_key=profiles)
        self.assertIsNone(m_rel)
        self.assertIn("related", code_rel)

        # Reject directional pronoun in reason.
        m_dir, code_dir = try_conservative_mirror(
            reverse_edge={**clean_rev, "reason_zh": "本题与候选题均用SAS判定三角形全等并求证对应边相等。"},
            docs_by_key=docs,
            profiles_by_key=profiles,
        )
        self.assertIsNone(m_dir)
        self.assertEqual(code_dir, "directional_wording_in_reason")

        # Reject implicit difficulty direction in diff.
        m_imp, code_imp = try_conservative_mirror(
            reverse_edge={**clean_rev, "diff_zh": "本题：基础入门；候选题：比前题更难且多一步辅助线。"},
            docs_by_key=docs,
            profiles_by_key=profiles,
        )
        self.assertIsNone(m_imp)
        self.assertEqual(code_imp, "implicit_direction_in_diff")

        # Reject 8a -> 8b cross-grade mirror.
        rev_8b = {**clean_rev, "source_key": "o_8b", "source_digest": docs["o_8b"]["content_digest"], "target_key": "n1", "target_digest": docs["n1"]["content_digest"]}
        m_cg, code_cg = try_conservative_mirror(reverse_edge=rev_8b, docs_by_key=docs, profiles_by_key=profiles)
        self.assertIsNone(m_cg)
        self.assertEqual(code_cg, "cross_grade_8a_to_8b_blocked")

        # Reject concept vs procedure mirror.
        rev_c = {**clean_rev, "target_key": "o_concept", "target_digest": docs["o_concept"]["content_digest"]}
        m_cf, code_cf = try_conservative_mirror(reverse_edge=rev_c, docs_by_key=docs, profiles_by_key=profiles)
        self.assertIsNone(m_cf)
        self.assertEqual(code_cf, "concept_firewall")

    def test_dual_deliverables_split(self) -> None:
        from package_edges import build_dual_edge_deliverables

        d = _fresh_dir("dual_edges")
        profiles, docs = self._sample_profiles_and_docs()
        entries = [
            {
                "source_key": "n1", "source_scope": "整题", "target_key": "o1", "target_scope": "整题",
                "tier": "variant", "reason_zh": "两题均用SAS判定三角形全等并求证对应边相等。",
                "diff_zh": "本题：中点条件；候选题：角平分线条件。",
                "source_digest": docs["n1"]["content_digest"], "source_asset_hashes": {},
                "target_digest": docs["o1"]["content_digest"], "target_asset_hashes": {},
                "judged_at": "2026-12-16", "provenance": "p",
            },
        ]
        res = build_dual_edge_deliverables(
            entries=entries,
            selected_keys=["n1"],
            docs_by_key=docs,
            questions_by_key={"n1": {"course_id": "new_c"}, "o1": {"course_id": "old_c"}},
            baseline_fingerprint={"b0_bank_sha256": "0" * 64, "baseline_edge_count": 0},
            pre_edges_by_k={},
            publish_dir=d / "publish",
        )
        self.assertEqual(res["full_count"], 1)
        self.assertEqual(res["internal_count"], 0)
        self.assertEqual(res["external_endpoint_count"], 1)
        deps = json.loads((d / "publish/package_edges_dependencies.json").read_text(encoding="utf-8"))
        self.assertTrue(deps["not_a_rust_sidecar"])
        self.assertEqual(deps["external_endpoints"][0]["source_key"], "o1")


class TestManualCompareAndBlockedStateMachine(unittest.TestCase):
    def test_manual_compare_validation_and_stale_key_rejection(self) -> None:
        from package_content import build_manual_compare_template, compute_compare_key, validate_and_index_manual_compare

        d = _fresh_dir("manual_cmp_test")
        ck = compute_compare_key(
            source_key="k1",
            scope="整题",
            stem_digest="a" * 64,
            blind_html_sha256="b" * 64,
            reference_answer_sha256="c" * 64,
        )
        tpl = build_manual_compare_template(
            run_id="pkg_r1",
            tasks=[{"source_key": "k1", "scope": "整题", "compare_key": ck}],
            dest=d / "manual_compare.template.json",
        )
        # Unedited template must be rejected.
        with self.assertRaises(ValueError):
            validate_and_index_manual_compare(
                manual_doc=tpl,
                expected_run_id="pkg_r1",
                expected_compare_keys={("k1", "整题"): ck},
            )
        # Valid human decision passes.
        filled = {
            "schema_version": 1,
            "run_id": "pkg_r1",
            "reviewer": "teacher-wang",
            "at": "2026-12-16T04:15:00Z",
            "items": [{"source_key": "k1", "scope": "整题", "compare_key": ck, "verdict": "agree", "basis": "化简后等价"}],
        }
        idx = validate_and_index_manual_compare(
            manual_doc=filled,
            expected_run_id="pkg_r1",
            expected_compare_keys={("k1", "整题"): ck},
        )
        self.assertEqual(idx[("k1", "整题")]["verdict"], "agree")

        # Stale compare_key rejected.
        stale = json.loads(json.dumps(filled))
        stale["items"][0]["compare_key"] = "0" * 64
        with self.assertRaises(ValueError):
            validate_and_index_manual_compare(
                manual_doc=stale,
                expected_run_id="pkg_r1",
                expected_compare_keys={("k1", "整题"): ck},
            )

    def test_blocked_event_in_manifest_blocks_resume_until_ack(self) -> None:
        import run_package_v2 as rpv

        d = _fresh_dir("blocked_ack_guard")
        manifest = {
            "schema_version": 1,
            "run_id": "pkg_blk_1",
            "mode": "edges-only",
            "tmp_dir": str(d / "tmp"),
            "w": str(d / "w"),
            "b0": str(d / "b0"),
            "base_data_dir": str(d / "base"),
            "source_snapshot": {},
            "exe": {"resolved_path": str(d / "nope.exe"), "sha256": "0" * 64},
            "selected_keys": [],
            "blocked_event": {"event_id": "blk_deadbeef1234", "stage": "solve"},
            "stages": {},
        }
        (d / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")

        # Without --ack-blocked -> immediate exit code 10 BEFORE touching EXE or network!
        with self.assertRaises(rpv.PipelineHalt) as ctx1:
            rpv.cmd_run(batch_dir=d, provider="replay")
        self.assertEqual(ctx1.exception.exit_code, 10)

        # Wrong --ack-blocked -> still exit code 10!
        with self.assertRaises(rpv.PipelineHalt) as ctx2:
            rpv.cmd_run(batch_dir=d, provider="replay", ack_blocked="blk_wrong")
        self.assertEqual(ctx2.exception.exit_code, 10)

        # Matching --ack-blocked clears blocked_event and advances to EXE check (exit code 3 because nope.exe missing).
        with self.assertRaises(rpv.PipelineHalt) as ctx3:
            rpv.cmd_run(batch_dir=d, provider="replay", ack_blocked="blk_deadbeef1234")
        self.assertEqual(ctx3.exception.exit_code, 3)
        reloaded = json.loads((d / "manifest.json").read_text(encoding="utf-8"))
        self.assertIsNone(reloaded["blocked_event"])
        self.assertEqual(reloaded["blocked_ack_history"][0]["event_id"], "blk_deadbeef1234")

    def test_normalize_answer_mathml_and_soft_warnings(self) -> None:
        from answers import audit_answer_soft_warnings, normalize_answer_mathml

        # 1. Parenthesized exponent attached to closing ')' + nested/multiple parens + mfrac
        raw = (
            '<div class="answer-solution"><p>解：'
            '<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow>'
            '<mo stretchy="false">(</mo><msup><mi>a</mi><mn>2</mn></msup><msup><mo stretchy="false">)</mo><mn>3</mn></msup>'
            '<mo>+</mo><mfrac><mrow><mo stretchy="false">(</mo><mi>x</mi><mo>−</mo><mn>2</mn><msup><mo stretchy="false">)</mo><mn>2</mn></msup></mrow><mrow><mi>x</mi></mrow></mfrac>'
            '</mrow></math></p>'
            '<p><math xmlns="http://www.w3.org/1998/Math/MathML"><mrow>'
            '<mo fence="true" stretchy="true">{</mo><mtable columnalign="left"><mtr><mtd><mi>A</mi><mi>B</mi><mo>=</mo><mi>D</mi><mi>E</mi></mtd></mtr></mtable>'
            '</mrow></math></p></div>'
        )
        norm = normalize_answer_mathml(raw)
        self.assertNotIn("ns0:", norm)
        self.assertIn(
            '<msup><mrow><mo stretchy="false">(</mo><msup><mi>a</mi><mn>2</mn></msup><mo stretchy="false">)</mo></mrow><mn>3</mn></msup>',
            norm,
        )
        self.assertIn(
            '<msup><mrow><mo stretchy="false">(</mo><mi>x</mi><mo>−</mo><mn>2</mn><mo stretchy="false">)</mo></mrow><mn>2</mn></msup>',
            norm,
        )
        self.assertIn('form="prefix"', norm)
        # Idempotent
        self.assertEqual(normalize_answer_mathml(norm), norm)

        # 2. Soft audit warnings catch all 4 real pitfalls and pass clean answers
        w_sym = audit_answer_soft_warnings(
            '<div class="answer-key"><p>A</p></div><div class="answer-solution"><p>D 选项图形是中心对称图形，不是轴对称图形.</p><p>故选 A.</p></div>',
            question_type="选择题",
            stem_text="下列标志中，是轴对称图形的是（）.",
        )
        self.assertEqual([w["code"] for w in w_sym], ["unverified_central_symmetry_claim"])

        w_sym_ok = audit_answer_soft_warnings(
            '<div class="answer-key"><p>A</p></div><div class="answer-solution"><p>B、C、D 选项均找不到对称轴，不是轴对称图形.</p><p>故选 A.</p></div>',
            question_type="选择题",
            stem_text="下列标志中，是轴对称图形的是（）.",
        )
        self.assertEqual(w_sym_ok, [])

        w_rat = audit_answer_soft_warnings(
            '<div class="answer-solution"><p>解：去分母得 21x=12(x+m).</p><p>检验：当 m=3 时，x=4，均符合题意. ∴ m=3.</p></div>',
            question_type="解答题",
            stem_text="每支中性笔比圆珠笔贵 m 元，求整数 m 的值.",
        )
        self.assertEqual(
            {w["code"] for w in w_rat},
            {"verify_merged_therefore", "rational_verify_missing_nonzero", "application_missing_final_answer"},
        )

        w_rat_ok = audit_answer_soft_warnings(
            '<div class="answer-solution"><p>解：去分母得 21x=12(x+m).</p>'
            '<p>检验：当 m=3 时，x=4，最简公分母 x(x+m)≠0，均符合题意.</p>'
            '<p>答：整数 m 的值为 3.</p></div>',
            question_type="解答题",
            stem_text="每支中性笔比圆珠笔贵 m 元，求整数 m 的值.",
        )
        self.assertEqual(w_rat_ok, [])

    def test_extract_ordered_page_assets_and_choice_need_draw(self) -> None:
        from prepare_package_batch import _infer_need_draw, extract_ordered_page_assets

        # asset_hashes intentionally sorted alphabetically by SHA (D, B, C, A)
        asset_hashes = {
            "/assets/03_d.svg": "0" * 64,
            "/assets/1e_b.svg": "1" * 64,
            "/assets/60_c.svg": "2" * 64,
            "/assets/83_a.svg": "3" * 64,
        }
        pages = [
            {
                "id": "p1",
                "html": (
                    '<div class="figure-group option-figure"><img alt="选项A" src="/assets/83_a.svg"><div class="figure-caption">A</div></div>'
                    '<div class="figure-group option-figure"><img alt="选项B" src="/assets/1e_b.svg"><div class="figure-caption">B</div></div>'
                    '<div class="figure-group option-figure"><img alt="选项C" src="/assets/60_c.svg"><div class="figure-caption">C</div></div>'
                    '<div class="figure-group option-figure"><img alt="选项D" src="/assets/03_d.svg"><div class="figure-caption">D</div></div>'
                ),
            }
        ]
        ordered = extract_ordered_page_assets(pages, asset_hashes)
        self.assertEqual(
            ordered,
            [
                ("/assets/83_a.svg", "A"),
                ("/assets/1e_b.svg", "B"),
                ("/assets/60_c.svg", "C"),
                ("/assets/03_d.svg", "D"),
            ],
        )

        # Choice question mentioning 尺规作图 must NOT trigger need_draw=True
        e = {"source_semantic_text": "下列尺规作图的方法中，能确定 AD=BD 的是（）."}
        self.assertFalse(_infer_need_draw(e, "选择题"))
        self.assertTrue(_infer_need_draw(e, "解答题"))

    def test_auxiliary_line_and_multi_method_figure_rules_and_soft_warnings(self) -> None:
        from answers import audit_answer_soft_warnings, strict_entries_for
        from package_content import build_combined_answer_rules_doc, build_solve_jobs

        # 1. Missing figure when geometry solution explicitly draws an auxiliary line
        w_missing = audit_answer_soft_warnings(
            '<div class="answer-key"><p>B</p></div>'
            '<div class="answer-solution"><p>解：过点 B 作 BE ⊥ AC 于点 E，由等面积法得 BE = 9.6.</p><p>故选 B.</p></div>',
            question_type="选择题",
            stem_text="如图，在△ABC中，AB=AC=10，BC=12，AD是边BC上的高，求BM+MN的最小值.",
        )
        self.assertEqual([w["code"] for w in w_missing], ["auxiliary_line_missing_figure"])

        # With <!--TIKZ:q9--> placeholder -> 0 warnings
        w_with_fig = audit_answer_soft_warnings(
            '<div class="answer-key"><p>B</p></div>'
            '<div class="answer-solution"><p>解：如图，过点 B 作 BE ⊥ AC 于点 E.</p>'
            '<div class="answer-figure"><!--TIKZ:q9--></div><p>故选 B.</p></div>',
            question_type="选择题",
            stem_text="如图，在△ABC中，AB=AC=10，BC=12，AD是边BC上的高，求BM+MN的最小值.",
        )
        self.assertEqual(w_with_fig, [])

        # Ordinary geometry proof quoting given stem condition -> 0 warnings (no false positive)
        w_given = audit_answer_soft_warnings(
            '<div class="answer-solution"><p>证明：∵ 过点 E 作 EF ⊥ BC，∴ ∠BFE = 90°.</p></div>',
            question_type="解答题",
            stem_text="如图，过点 E 作 EF ⊥ BC，交 BC 的延长线于点 F，求证△ABC≌△BEF.",
        )
        self.assertEqual(w_given, [])

        # Pure algebra multi-method (no auxiliary lines) -> 0 warnings
        w_alg_multi = audit_answer_soft_warnings(
            '<div class="answer-solution"><p>方法一：分离常数得 b/a = m + (3−6m)/a.</p>'
            '<p>方法二：设 b/a = k，则 (k−m)a = 3−6m.</p></div>',
            question_type="解答题",
            stem_text="已知 ad=bc，若 b/a 是与 a 无关的定值，求 m 的值.",
        )
        self.assertEqual(w_alg_multi, [])

        # 2. Multi-method geometry where 2 methods add auxiliary lines but share only 1 figure -> warns
        html_two_methods_one_fig = (
            '<div class="answer-solution">'
            '<p>证明：方法一：延长 BC 至点 D，使 CD = BC，连接 AD.</p>'
            '<div class="answer-figure"><!--TIKZ:q20_m1--></div>'
            '<p>方法二：在 ∠ACB 内部作射线 CD 交 AB 于点 D，使 ∠BCD = ∠B.</p>'
            '</div>'
        )
        w_shared = audit_answer_soft_warnings(
            html_two_methods_one_fig,
            question_type="解答题",
            stem_text="如图，在Rt△ABC中，∠ACB=90°，若AB=2BC，求证∠BAC=30°.",
        )
        self.assertEqual([w["code"] for w in w_shared], ["multi_method_shared_auxiliary_figure"])

        # Separate slots q20_m1 & q20_m2 -> 0 warnings
        html_two_methods_two_figs = (
            '<div class="answer-solution">'
            '<p>证明：方法一：延长 BC 至点 D，使 CD = BC，连接 AD.</p>'
            '<div class="answer-figure"><!--TIKZ:q20_m1--></div>'
            '<p>方法二：在 ∠ACB 内部作射线 CD 交 AB 于点 D，使 ∠BCD = ∠B.</p>'
            '<div class="answer-figure"><!--TIKZ:q20_m2--></div>'
            '</div>'
        )
        self.assertEqual(
            audit_answer_soft_warnings(
                html_two_methods_two_figs,
                question_type="解答题",
                stem_text="如图，在Rt△ABC中，∠ACB=90°，若AB=2BC，求证∠BAC=30°.",
            ),
            [],
        )

        # 3. strict_entries_for accepts per-method stems with valid source scope="整题", rejects scope="方法一"
        batch = {
            "batch_id": "pkg_001_img",
            "questions": [
                {
                    "qid": 20,
                    "source_key": "k20",
                    "question_type": "解答题",
                    "scopes_hint": ["整题"],
                    "need_draw": False,
                    "readable_text": "如图，在Rt△ABC中，∠ACB=90°，若AB=2BC，求证∠BAC=30°.",
                }
            ],
        }
        valid_out = {
            "batch_id": "pkg_001_img",
            "answers": [{"qid": 20, "source_key": "k20", "answer_html": html_two_methods_two_figs}],
            "figure_specs": [
                {
                    "qid": 20,
                    "stem": "q20_m1",
                    "slot": "q20_m1",
                    "scope": "整题",
                    "kind": "auxiliary",
                    "role": "diagram",
                    "complexity": "simple",
                    "description": "方法一：延长 BC 至 D 使 CD=BC，虚线连 AD.",
                },
                {
                    "qid": 20,
                    "stem": "q20_m2",
                    "slot": "q20_m2",
                    "scope": "整题",
                    "kind": "auxiliary",
                    "role": "diagram",
                    "complexity": "simple",
                    "description": "方法二：在∠ACB内作虚线CD交AB于D，标等角弧.",
                },
            ],
        }
        rows, figs = strict_entries_for(batch, valid_out)
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["soft_warnings"], [])
        self.assertEqual([f["stem"] for f in figs], ["q20_m1", "q20_m2"])

        bad_scope_out = json.loads(json.dumps(valid_out))
        bad_scope_out["figure_specs"][0]["scope"] = "方法一"
        with self.assertRaises(ValueError):
            strict_entries_for(batch, bad_scope_out)

        # 4. Combined rules doc & solve job prompt both carry the updated policy
        d = _fresh_dir("solve_rules_policy")
        q_md = d / "public/batches/pkg_001/questions.md"
        q_md.parent.mkdir(parents=True, exist_ok=True)
        q_md.write_text("# Q", encoding="utf-8")
        (d / "batches").mkdir(parents=True, exist_ok=True)
        (d / "batches/manifest.json").write_text(
            json.dumps(
                [
                    {
                        "batch_id": "pkg_001",
                        "count": 1,
                        "qids": [20],
                        "upload_files": [{"path": str(q_md), "sha256": "0" * 64}],
                    }
                ]
            ),
            encoding="utf-8",
        )
        rules_meta = build_combined_answer_rules_doc(d / "public/rules/combined.md")
        rules_txt = Path(rules_meta["path"]).read_text(encoding="utf-8")
        self.assertIn("克制且等价难度的一题多解", rules_txt)
        self.assertIn("硬凑多解", rules_txt)
        self.assertIn("涉及添加辅助线", rules_txt)
        self.assertIn("q123_m1", rules_txt)

        jobs = build_solve_jobs(work_dir=d)
        self.assertEqual(len(jobs), 1)
        self.assertIn("一题多解务必克制", jobs[0].prompt)
        self.assertIn("涉及添加辅助线", jobs[0].prompt)
        self.assertIn("q<qid>_m1", jobs[0].prompt)

    def test_pack_pngs_for_job_flattens_rgba_on_white(self) -> None:
        from PIL import Image
        from package_edges import _pack_pngs_for_job

        d = _fresh_dir("pack_pngs_rgba_white")
        src_dir = d / "src"
        src_dir.mkdir(parents=True, exist_ok=True)
        labeled: list[tuple[str, Path]] = []
        for idx in range(5):
            # Transparent RGBA PNG whose transparent pixels have RGB=(0,0,0), A=0
            im = Image.new("RGBA", (120, 80), (0, 0, 0, 0))
            for x in range(40, 80):
                im.putpixel((x, 40), (0, 0, 0, 255))
            p = src_dir / f"diag_{idx}.png"
            im.save(p, "PNG")
            labeled.append((f"Q{idx}_fig", p))

        attachments, locs = _pack_pngs_for_job(
            labeled_pngs=labeled,
            out_dir=d / "out",
            max_attachments=2,  # forces 2x2 sheet packing
        )
        self.assertEqual(len(attachments), 2)
        self.assertEqual(locs["Q0_fig"], "SHEET_01.png[TL]")
        with Image.open(attachments[0]["path"]) as sheet:
            # Sample inside the pasted TL image area (where transparent pixels landed)
            self.assertEqual(sheet.mode, "RGB")
            px = sheet.getpixel((400, 42 + 280 - 20))
            self.assertEqual(px, (255, 255, 255))

    def test_shared_web_runner_workers_default_session_reuse_and_cached_skip(self) -> None:
        from common import digest
        from run_package_v2 import DEFAULT_WEB_WORKERS, _SharedWebRunner, build_parser, default_web_workers
        from web_runner import TransportJob

        ap = build_parser()
        args_run = ap.parse_args(["run", "--batch-dir", "F:/tmp/x"])
        self.assertEqual(args_run.workers, DEFAULT_WEB_WORKERS)
        self.assertEqual(default_web_workers(env={"GEMINI_MCP_DRIVE_MODE": "off"}), 3)
        self.assertEqual(
            default_web_workers(env={"GEMINI_MCP_DRIVE_REMOTE": "gdrive:cache", "GEMINI_MCP_DRIVE_MODE": "always"}),
            3,
        )
        args_res = ap.parse_args(["resume", "--batch-dir", "F:/tmp/x", "--workers", "4"])
        self.assertEqual(args_res.workers, 4)

        d = _fresh_dir("shared_web_runner_reuse")
        pub = d / "public"
        pub.mkdir(parents=True, exist_ok=True)
        f = pub / "pkt.md"
        f.write_text("# pkt", encoding="utf-8")
        f_sha = digest(f)

        def make_job(stage: str, jid: str) -> TransportJob:
            return TransportJob(
                job_id=jid,
                stage=stage,
                input_sha256=f"sha_{stage}_{jid}",
                model="gemini-neon-task",
                prompt=f"prompt {jid}",
                files=[{"path": str(f.resolve()), "sha256": f_sha}],
            )

        calls: list[str] = []
        inflight: set[str] = set()
        polls: dict[str, int] = {}
        max_inflight = 0
        seq = 0

        def fake_tool(name: str, args: dict) -> dict:
            nonlocal seq, max_inflight
            calls.append(name)
            if name == "gemini_list_task_models":
                return {"models": ["gemini-neon-task"], "usable": True}
            if name == "gemini_run_task":
                # Multi-worker mode submits with wait_seconds=0
                self.assertEqual(args["wait_seconds"], 0)
                seq += 1
                tid = f"t_{seq}"
                inflight.add(tid)
                polls[tid] = 0
                max_inflight = max(max_inflight, len(inflight))
                return {"status": "running", "task_id": tid}
            if name == "gemini_task_result":
                tid = args["task_id"]
                polls[tid] += 1
                if polls[tid] < 2:
                    return {"status": "running", "task_id": tid}
                inflight.discard(tid)
                return {"status": "succeeded", "task_id": tid, "text": json.dumps({"ok": tid})}
            raise AssertionError(f"Unexpected tool {name}")

        jobs_root = d / "private/jobs"
        with _SharedWebRunner(lock_path=d / "g.lock", workers=3, tool_caller=fake_tool) as runner:
            out1 = runner.run_jobs(
                [make_job("classify", f"cls_{i}") for i in range(1, 5)],
                jobs_root=jobs_root,
                allowed_roots=[pub],
            )
            out2 = runner.run_jobs(
                [make_job("edges_a", f"ea_{i}") for i in range(1, 4)],
                jobs_root=jobs_root,
                allowed_roots=[pub],
            )
            self.assertEqual(len(out1), 4)
            self.assertEqual(len(out2), 3)
            # Single persistent session across both stages => preflight only ran ONCE!
            self.assertEqual(calls.count("gemini_list_task_models"), 1)
            self.assertGreaterEqual(max_inflight, 2)

        # Fully cached re-run must not open MCP session or call preflight at all.
        calls.clear()
        with _SharedWebRunner(lock_path=d / "g.lock", workers=3, tool_caller=fake_tool) as runner2:
            out_cached = runner2.run_jobs(
                [make_job("classify", f"cls_{i}") for i in range(1, 5)],
                jobs_root=jobs_root,
                allowed_roots=[pub],
            )
            self.assertEqual(len(out_cached), 4)
            self.assertEqual(calls, [])

    def test_solve_classify_2x2_sheet_packing_and_edges_hub_clustering(self) -> None:
        from PIL import Image
        from common import digest
        from package_content import build_classify_jobs
        from package_edges import build_edge_jobs
        from prepare_package_batch import prepare_batch

        d = _fresh_dir("pack_sheets_and_hub_cluster")
        ws = d / "ws"
        assets_dir = ws / "assets"
        assets_dir.mkdir(parents=True, exist_ok=True)

        # Create 12 distinct small PNG assets so 12 questions (with 1-2 figs each) exceed single-attachment limit 7/8.
        entries = []
        ready_answers = []
        exp_by_id = {}
        for idx in range(1, 13):
            img_paths = []
            asset_hashes = {}
            html_imgs = []
            for sub in range(2 if idx <= 6 else 1):
                fname = f"q{idx}_f{sub}.png"
                p = assets_dir / fname
                im = Image.new("RGB", (100, 80), "white")
                im.putpixel((10 + idx, 10 + sub), (0, 0, 0))
                im.save(p, "PNG")
                sha = digest(p)
                asset_hashes[f"assets/{fname}"] = sha
                img_paths.append(str(p.resolve()))
                html_imgs.append(f'<img src="assets/{fname}" alt="图{sub + 1}"/>')
            sk = f"course:t:q{idx}"
            ent = {
                "id": 100 + idx,
                "source_key": sk,
                "expected_revision": 1,
                "profile_revision": 1,
                "content_digest": f"{idx:064x}",
                "asset_hashes": asset_hashes,
                "answer_digest": f"{0:064x}",
                "question_type": "解答题",
                "source_semantic_text": f"题目 {idx}",
                "pages": [{"html": f"<p>第{idx}题</p>" + "".join(html_imgs)}],
            }
            entries.append(ent)
            exp_by_id[100 + idx] = ent
            ready_answers.append(
                {
                    "qid": 100 + idx,
                    "source_key": sk,
                    "question_type": "解答题",
                    "chapter": "八上",
                    "lesson": "测试",
                    "answer_html": '<div class="answer-solution"><p>解：略.</p></div>',
                    "approved_images": img_paths,
                }
            )
        # Also add 4 pure-text questions to verify text/img separation.
        for idx in range(13, 17):
            sk = f"course:t:q{idx}"
            ent = {
                "id": 100 + idx,
                "source_key": sk,
                "expected_revision": 1,
                "profile_revision": 1,
                "content_digest": f"{idx:064x}",
                "asset_hashes": {},
                "answer_digest": f"{0:064x}",
                "question_type": "选择题",
                "source_semantic_text": f"文字题 {idx}",
                "pages": [{"html": f"<p>文字题{idx}</p>"}],
            }
            entries.append(ent)
            exp_by_id[100 + idx] = ent
            ready_answers.append(
                {
                    "qid": 100 + idx,
                    "source_key": sk,
                    "question_type": "选择题",
                    "chapter": "八上",
                    "lesson": "测试",
                    "answer_html": '<div class="answer-key">A</div><div class="answer-solution"><p>故选 A.</p></div>',
                    "approved_images": [],
                }
            )

        export_path = d / "exported.json"
        export_path.write_text(
            json.dumps({"format": "math-bank-retrieval-input", "entries": entries}, ensure_ascii=False),
            encoding="utf-8",
        )
        summary = prepare_batch(export_json=export_path, work_dir=d / "solve_work", data_dir=ws)
        # 4 text -> 1 text batch; 12 img (18 figs total) -> 2 evenly balanced img batches (6 + 6) instead of 8 + 4!
        self.assertEqual(summary["batch_count"], 3)
        manifest = json.loads((d / "solve_work/batches/manifest.json").read_text(encoding="utf-8"))
        # First img batch has 6 questions (12 figs) packed into 3 2x2 SHEET_*.png files (< 7 slots)
        img_b1 = manifest[1]
        img_b2 = manifest[2]
        self.assertEqual([img_b1["count"], img_b2["count"]], [6, 6])
        self.assertLessEqual(img_b1["n_images"], 7)
        self.assertTrue(any(Path(u["path"]).name.startswith("SHEET_") for u in img_b1["upload_files"]))

        # Classify jobs: 12 img (18 figs) + 4 text -> optimal tail merge packs into 2 batches (8 + 8) saving 1 Gemini call!
        curr = {"nodes_sha256": "0" * 64, "count": 1, "valid_ids": ["pep:8a:14.2"], "hierarchy": [{"id": "pep:8a:14.2", "volume": "8a", "kind": "sec", "path_zh": "全等"}]}
        cls_jobs = build_classify_jobs(
            work_dir=d / "cls_work",
            ready_answers=ready_answers,
            exp_by_id=exp_by_id,
            curriculum_info=curr,
            tikz_pngs_by_key={},
        )
        self.assertEqual(len(cls_jobs), 2)
        self.assertTrue(all(len(j.files) <= 10 for j in cls_jobs))
        self.assertTrue(any(Path(f["path"]).name.startswith("SHEET_") for f in cls_jobs[0].files))
        # Tiny mixed package (2 text + 1 img) also stays in a single cls_001 batch
        tiny_cls = build_classify_jobs(
            work_dir=d / "cls_tiny",
            ready_answers=[ready_answers[12], ready_answers[0], ready_answers[13]],
            exp_by_id=exp_by_id,
            curriculum_info=curr,
            tikz_pngs_by_key={},
        )
        self.assertEqual(len(tiny_cls), 1)
        self.assertEqual(tiny_cls[0].job_id, "cls_001")

        # Edges hub clustering: 2 new targets hit by 10 old sources in scattered order -> grouped by target_key!
        docs_by_key = {}
        q_by_key = {}
        prof_by_key = {}
        drafts_by_key = {}
        for idx, ent in enumerate(entries[:12], 1):
            sk = ent["source_key"]
            docs_by_key[sk] = {
                "id": ent["id"],
                "source_key": sk,
                "domain": "geometry",
                "curriculum_nodes": ["pep:8a:14.2"],
                "content_digest": ent["content_digest"],
                "asset_hashes": ent["asset_hashes"],
                "approved_images": [str((assets_dir / Path(k).name).resolve()) for k in ent["asset_hashes"]],
            }
            q_by_key[sk] = ent
            prof_by_key[sk] = {"parts": [{"scope": "整题", "goal": "prove", "model_id": "congruence_direct"}]}
            drafts_by_key[sk] = {"draft": {"html": "<p>解：略.</p>"}}
        # Interleave O -> N pairs alternating targets q1 and q2
        scattered_plan_b = []
        for o_i in range(3, 13):
            for t_i in (1, 2):
                scattered_plan_b.append({"source_key": f"course:t:q{o_i}", "target_key": f"course:t:q{t_i}"})
        edge_jobs = build_edge_jobs(
            work_dir=d / "edge_work",
            stage_name="edges_b",
            planned_items=scattered_plan_b,
            docs_by_key=docs_by_key,
            questions_by_key=q_by_key,
            drafts_by_key=drafts_by_key,
            profiles_by_key=prof_by_key,
            img_pairs_per_job=10,
        )
        self.assertEqual(len(edge_jobs), 2)
        # First batch should hold ALL 10 pairs targeting q1; second batch ALL 10 targeting q2!
        t_batch0 = {tk for _, tk in edge_jobs[0].metadata["expected_pairs"]}
        t_batch1 = {tk for _, tk in edge_jobs[1].metadata["expected_pairs"]}
        self.assertEqual(t_batch0, {"course:t:q1"})
        self.assertEqual(t_batch1, {"course:t:q2"})

    def test_resume_published_batch_short_circuits_without_web_session(self) -> None:
        from unittest.mock import patch
        from common import digest
        from package_store import CLONE_MARKER_NAME, snapshot_source_dir
        import run_package_v2 as rpv2

        d = _fresh_dir("resume_published_short_circuit")
        base_dir = d / "base"
        base_dir.mkdir(parents=True, exist_ok=True)
        (base_dir / "bank.sqlite3").write_bytes(b"sqlite-base")
        snap = snapshot_source_dir(base_dir)

        w_dir = d / "workspaces/W"
        b0_dir = d / "workspaces/B0"
        w_dir.mkdir(parents=True, exist_ok=True)
        b0_dir.mkdir(parents=True, exist_ok=True)
        (w_dir / "bank.sqlite3").write_bytes(b"sqlite-w")
        (w_dir / CLONE_MARKER_NAME).write_text(
            json.dumps({"schema_version": 1, "run_id": "run_pub_test", "base_data_dir": str(base_dir)}),
            encoding="utf-8",
        )

        fake_exe = d / "fake-feichang.exe"
        fake_exe.write_bytes(b"exe")
        pub = d / "publish"
        pub.mkdir(parents=True, exist_ok=True)
        (pub / "audit.json").write_text(json.dumps({"skip_edges": False}), encoding="utf-8")
        (pub / "package_edges_v1.json").write_text(json.dumps({"entries": []}), encoding="utf-8")
        commit_doc = {
            "run_id": "run_pub_test",
            "deliverables_sha256": {
                "audit.json": digest(pub / "audit.json"),
                "package_edges_v1.json": digest(pub / "package_edges_v1.json"),
            },
        }
        (pub / "commit.json").write_text(json.dumps(commit_doc), encoding="utf-8")

        manifest = {
            "schema_version": 1,
            "run_id": "run_pub_test",
            "mode": "package",
            "state": "PUBLISHED",
            "tmp_dir": str(d / "tmp"),
            "base_data_dir": str(base_dir),
            "w": str(w_dir),
            "b0": str(b0_dir),
            "source_snapshot": snap,
            "exe": {"resolved_path": str(fake_exe), "sha256": digest(fake_exe)},
            "commit_sha256": digest(pub / "commit.json"),
            "blocked_event": None,
            "stages": {},
        }
        (d / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")

        def _forbid_web(*args, **kwargs):
            raise AssertionError("Published resume must never invoke web or stages")

        with patch.object(rpv2, "_SharedWebRunner", side_effect=_forbid_web):
            res = rpv2.cmd_run(
                batch_dir=d,
                provider="web",
                web_scopes=["new", "old", "ref"],
                workers=3,
            )
        self.assertEqual(res["state"], "PUBLISHED")
        self.assertEqual(res["commit_sha256"], digest(pub / "commit.json"))

    def test_t5_compact_trailing_sheets_and_clean_chinese_labels(self) -> None:
        from PIL import Image
        from prepare_package_batch import pack_labeled_pngs_for_job, sanitize_image_label

        # Clean ASCII label normalization (no '__' or '___7' artifacts from '图①'/'图②')
        self.assertEqual(sanitize_image_label("图①"), "fig1")
        self.assertEqual(sanitize_image_label("图②"), "fig2")
        self.assertEqual(sanitize_image_label("选项A"), "optA")
        self.assertEqual(sanitize_image_label("示意图", fallback="fig2"), "fig2")
        self.assertEqual(sanitize_image_label("图 10"), "fig10")

        d = _fresh_dir("t5_compact_sheets")
        src_dir = d / "src"
        src_dir.mkdir(parents=True, exist_ok=True)
        imgs: list[tuple[str, Path]] = []
        for idx in range(6):
            p = src_dir / f"f{idx}.png"
            Image.new("RGB", (200, 120), "white").save(p, "PNG")
            imgs.append((f"Q{idx}_fig{idx + 1}", p))

        # 5 images with max_attachments=2 -> SHEET_01 (2x2: 1600x1204) + SHEET_02 (compact 1x1: 800x602)
        att5, loc5 = pack_labeled_pngs_for_job(labeled_pngs=imgs[:5], out_dir=d / "out5", max_attachments=2)
        self.assertEqual(len(att5), 2)
        with Image.open(att5[0]["path"]) as s1, Image.open(att5[1]["path"]) as s2:
            self.assertEqual(s1.size, (1600, 1204))
            self.assertEqual(s2.size, (800, 602))
        self.assertEqual(loc5["Q0_fig1"], "SHEET_01.png[TL]")
        self.assertEqual(loc5["Q4_fig5"], "SHEET_02.png")

        # 6 images with max_attachments=2 -> SHEET_01 (2x2: 1600x1204) + SHEET_02 (compact 2x1: 1600x602)
        att6, loc6 = pack_labeled_pngs_for_job(labeled_pngs=imgs[:6], out_dir=d / "out6", max_attachments=2)
        self.assertEqual(len(att6), 2)
        with Image.open(att6[0]["path"]) as s1, Image.open(att6[1]["path"]) as s2:
            self.assertEqual(s1.size, (1600, 1204))
            self.assertEqual(s2.size, (1600, 602))
        self.assertEqual(loc6["Q4_fig5"], "SHEET_02.png[TL]")
        self.assertEqual(loc6["Q5_fig6"], "SHEET_02.png[TR]")


if __name__ == "__main__":
    unittest.main(verbosity=2)
