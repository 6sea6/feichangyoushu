import json
import shutil
import sys
import unittest
from pathlib import Path

PIPE_DIR = Path(__file__).resolve().parents[1]
if str(PIPE_DIR) not in sys.path:
    sys.path.insert(0, str(PIPE_DIR))

import answer_audit_rewrite as mod
import math_text
import threading
import time
from web_runner import TransportBlockedError, TransportJob, WebGeminiTransport

TEST_TMP_ROOT = PIPE_DIR.parents[1] / ".build" / "answer_audit_unit_tests"


def _fresh_dir(name: str) -> Path:
    d = TEST_TMP_ROOT / name
    if d.exists():
        shutil.rmtree(d)
    d.mkdir(parents=True, exist_ok=True)
    return d


class TestAnswerAuditRewrite(unittest.TestCase):
    def test_math_text_legacy_fraction_sup_sub(self):
        html = (
            '<p>面积为<span class="fraction"><span><span>5</span></span><span><span>4</span></span></span>，'
            'x<sup>2</sup>+y<sub>1</sub>=a<sup>n+1</sup>.</p>'
        )
        out = math_text.html_to_readable(html)
        self.assertIn("(5)/(4)", out)
        self.assertIn("x^2", out)
        self.assertIn("y_1", out)
        self.assertIn("a^(n+1)", out)

    def test_keep_existing_svg_token_roundtrip(self):
        svg0 = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path d="M0 0L5 5"/></svg>'
        svg1 = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><circle cx="5" cy="5" r="3"/></svg>'
        html = f'<div class="answer-solution"><p>图1</p>{svg0}<p>图2</p>{svg1}</div>'
        tok, svgs = mod.strip_existing_svgs_to_tokens(html)
        self.assertEqual(len(svgs), 2)
        self.assertIn("<!--KEEP_EXISTING_SVG:0-->", tok)
        self.assertIn("<!--KEEP_EXISTING_SVG:1-->", tok)
        self.assertNotIn("<svg", tok)
        self.assertEqual(mod.restore_kept_svgs(tok, svgs), html)
        with self.assertRaises(ValueError):
            mod.restore_kept_svgs("<!--KEEP_EXISTING_SVG:2-->", svgs)

    def test_web_runner_raw_text_preserves_latex_backslashes(self):
        tex_reply = (
            "```tex\n"
            "\\documentclass[tikz,border=4pt]{standalone}\n"
            "\\begin{document}\n"
            "\\begin{tikzpicture}\\draw (0,0)--(1,0) node[right]{$\\frac{1}{2}$};\\end{tikzpicture}\n"
            "\\end{document}\n"
            "```"
        )
        calls = []

        def fake_tool(name, args):
            calls.append((name, args))
            if name == "gemini_list_task_models":
                return {"usable": True, "models": [{"name": "gemini-neon-task", "available": True}]}
            if name == "gemini_run_task":
                return {"status": "succeeded", "task_id": "t_raw_1", "model": "gemini-neon-task", "text": tex_reply}
            raise AssertionError(f"Unexpected tool {name}")

        root = _fresh_dir("raw_text_latex")
        transport = WebGeminiTransport(
            lock_path=root / ".lock",
            min_pace_seconds=0.0,
            tool_caller=fake_tool,
        )
        job = TransportJob(
            job_id="q277_r1_draw",
            stage="tikz_draw",
            input_sha256="a" * 64,
            model="gemini-neon-task",
            prompt="draw",
            files=[],
            output_contract_version="raw_text",
        )
        res = transport.run_jobs([job], jobs_root=root / "jobs")
        self.assertIn("\\documentclass[tikz,border=4pt]{standalone}", res["q277_r1_draw"]["text"])
        self.assertIn("\\frac{1}{2}", res["q277_r1_draw"]["text"])
        self.assertIn("node[right]", res["q277_r1_draw"]["text"])

    def test_validate_audit_reply_guards_and_top_level_specs(self):
        batch = {
            "batch_id": "b001",
            "questions": [
                {
                    "qid": 10,
                    "source_key": "sk:10",
                    "question_type": "填空题",
                    "plain_text": "如图，在△ABC中，BE平分∠ABC。",
                    "scopes_hint": ["整题"],
                    "existing_svg_files": [],
                    "native_warnings": ["rational_check"],
                    "soft_warnings": [],
                }
            ],
        }
        records = {
            10: {
                "profile": {
                    "source_key": "sk:10",
                    "expected_revision": 1,
                    "binding_mode": "revision",
                    "profile_revision": 1,
                    "content_digest": "0" * 64,
                    "asset_hashes": {},
                    "answer_digest": "0" * 64,
                    "semantic_version": 2,
                    "quality_version": 1,
                    "status": "usable",
                    "domain": "geometry",
                    "reasons": [],
                    "curriculum_nodes": ["pep:8a:14.3"],
                    "entities": [],
                    "facts": [],
                    "anchors": [],
                    "provenance": "test",
                    "parts": [
                        {
                            "scope": "整题",
                            "goal": "find_area",
                            "conditions": [],
                            "variants": [],
                            "routes": [],
                            "model_id": "angle_bisector_distance",
                            "secondary_models": [],
                            "solution_summary": "过点作垂线用角平分线等距求面积。",
                        }
                    ],
                },
                "draft": {"html": "", "origin": "no_reference_solve", "verification": "self_checked"},
            }
        }
        td = _fresh_dir("validate_guards")
        # 1. Refuses keep when native_warnings exist
        with self.assertRaises(ValueError):
            mod._validate_audit_reply(
                batch,
                {"batch_id": "b001", "results": [{"qid": 10, "source_key": "sk:10", "action": "keep", "reason": "ok"}]},
                records,
                td,
            )
        # 2. Accepts rewrite with top-level figure_specs merged cleanly
        parsed = {
            "batch_id": "b001",
            "results": [
                {
                    "qid": 10,
                    "source_key": "sk:10",
                    "action": "rewrite",
                    "reason": "补充辅助线插图",
                    "answer_html": (
                        '<div class="answer-key"><p>5</p></div>'
                        '<div class="answer-solution">'
                        '<p>解：过点 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>E</mi></mrow></math> '
                        '作 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>E</mi><mi>G</mi><mo>⊥</mo><mi>A</mi><mi>B</mi></mrow></math> 于点 '
                        '<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>G</mi></mrow></math>.</p>'
                        '<div class="answer-figure"><!--TIKZ:q10--></div>'
                        "<p>故面积为 5.</p></div>"
                    ),
                }
            ],
            "figure_specs": [
                {
                    "stem": "q10",
                    "slot": "q10",
                    "qid": 10,
                    "scope": "整题",
                    "kind": "auxiliary",
                    "role": "diagram",
                    "complexity": "simple",
                    "description": "保留原图并画虚线辅助线 EG⊥AB 于 G。",
                }
            ],
        }
        mod._validate_audit_reply(batch, parsed, records, td)
        self.assertEqual(len(parsed["results"][0]["figure_specs"]), 1)
        self.assertEqual(parsed["results"][0]["figure_specs"][0]["stem"], "q10")

    def test_open_rgb_on_white_composites_transparent_rgba(self):
        from PIL import Image

        td = _fresh_dir("rgba_white")
        p = td / "transparent.png"
        im = Image.new("RGBA", (16, 16), (0, 0, 0, 0))
        im.putpixel((8, 8), (0, 0, 0, 255))
        im.save(p, "PNG")
        rgb = mod._open_rgb_on_white(p)
        self.assertEqual(rgb.mode, "RGB")
        self.assertEqual(rgb.getpixel((0, 0)), (255, 255, 255))
        self.assertEqual(rgb.getpixel((8, 8)), (0, 0, 0))

    def test_cli_default_concurrency_is_three(self):
        parser = mod.build_parser()
        a_run = parser.parse_args(["run-audit", "--work-dir", "F:/tmp/w"])
        a_fig = parser.parse_args(["draw-figures", "--work-dir", "F:/tmp/w"])
        self.assertEqual(a_run.concurrency, 3)
        self.assertEqual(a_fig.concurrency, 3)
        self.assertEqual(mod._parse_concurrency(3), 3)
        with self.assertRaises(ValueError):
            mod._parse_concurrency(0)
        with self.assertRaises(ValueError):
            mod._parse_concurrency(7)

    def test_web_runner_three_concurrency_persistent_session_and_overlap(self):
        root = _fresh_dir("three_concurrency_overlap")
        submitted: list[str] = []
        poll_counts: dict[str, int] = {}
        preflights = 0
        waits_seen: list[tuple[str, int]] = []

        def fake_tool(name, args):
            nonlocal preflights
            if name == "gemini_list_task_models":
                preflights += 1
                return {"usable": True, "models": [{"name": "gemini-neon-task", "available": True}]}
            if name == "gemini_run_task":
                waits_seen.append((name, int(args["wait_seconds"])))
                tid = f"t_{len(submitted) + 1}"
                submitted.append(tid)
                return {"status": "queued", "task_id": tid, "model": args["model"]}
            if name == "gemini_task_result":
                waits_seen.append((name, int(args["wait_seconds"])))
                tid = args["task_id"]
                poll_counts[tid] = poll_counts.get(tid, 0) + 1
                # Keep tasks running until all 3 slots have submitted (proves true concurrent overlap!)
                if len(submitted) < 3 or poll_counts[tid] < 2:
                    return {"status": "running", "task_id": tid}
                return {"status": "succeeded", "task_id": tid, "text": json.dumps({"ok": tid})}
            raise AssertionError(f"Unexpected tool {name}")

        transport = WebGeminiTransport(
            lock_path=root / ".lock",
            workers=3,
            min_pace_seconds=0.0,
            upload_spacing=0.0,
            poll_sleep=0.01,
            tool_caller=fake_tool,
        )
        jobs = [
            TransportJob(
                job_id=f"j{i}",
                stage="audit",
                input_sha256=f"{i}" * 64,
                model="gemini-neon-task",
                prompt=f"job {i}",
                files=[],
            )
            for i in range(1, 4)
        ]
        # Verify single persistent session reuses 1 preflight across run_jobs + nested single-job call
        with transport.session(jobs_root=root / "jobs", models=["gemini-neon-task"]):
            res = transport.run_jobs(jobs, jobs_root=root / "jobs")
            extra_job = TransportJob(
                job_id="j4",
                stage="tikz_draw",
                input_sha256="4" * 64,
                model="gemini-neon-task",
                prompt="job 4",
                files=[],
            )
            res2 = transport.run_jobs([extra_job], jobs_root=root / "jobs")

        self.assertEqual(preflights, 1)
        self.assertEqual(set(res.keys()), {"j1", "j2", "j3"})
        self.assertIn("j4", res2)
        self.assertTrue(all(w == 0 for _, w in waits_seen), f"Expected wait_seconds=0 in concurrent mode: {waits_seen}")

    def test_web_runner_blocked_propagates_across_concurrent_slots(self):
        root = _fresh_dir("concurrent_blocked")
        submitted = 0
        calls: list[str] = []

        def fake_tool(name, args):
            nonlocal submitted
            calls.append(name)
            if name == "gemini_list_task_models":
                return {"usable": True, "models": [{"name": "gemini-neon-task", "available": True}]}
            if name == "gemini_run_task":
                submitted += 1
                return {"status": "running", "task_id": f"blk_{submitted}"}
            if name == "gemini_task_result":
                if args["task_id"] == "blk_1":
                    return {"status": "failed", "blocked": True, "error": {"blocked": True, "message": "429 challenge"}}
                return {"status": "running", "task_id": args["task_id"]}
            raise AssertionError(f"Unexpected tool {name}")

        transport = WebGeminiTransport(
            lock_path=root / ".lock",
            workers=3,
            min_pace_seconds=0.0,
            upload_spacing=0.0,
            poll_sleep=0.01,
            tool_caller=fake_tool,
        )
        jobs = [
            TransportJob(
                job_id=f"b{i}",
                stage="audit",
                input_sha256=f"{i}" * 64,
                model="gemini-neon-task",
                prompt=f"p{i}",
                files=[],
            )
            for i in range(1, 7)
        ]
        with self.assertRaises(TransportBlockedError) as ctx:
            transport.run_jobs(jobs, jobs_root=root / "jobs")
        self.assertEqual(ctx.exception.exit_code, 10)
        # Never submits all 6 jobs after blocked triggers in the first wave
        self.assertLessEqual(submitted, 3)

    def test_web_runner_orphan_pending_task_archives_and_resubmits_once(self):
        root = _fresh_dir("orphan_pending_recovery")
        job = TransportJob(
            job_id="fig_orphan",
            stage="tikz_draw",
            input_sha256="c" * 64,
            model="gemini-neon-task",
            prompt="draw",
            files=[],
            output_contract_version="raw_text",
        )
        jdir = root / "jobs" / "tikz_draw" / "fig_orphan"
        jdir.mkdir(parents=True, exist_ok=True)
        (jdir / "pending_task.json").write_text(
            json.dumps(
                {
                    "job_id": job.job_id,
                    "stage": job.stage,
                    "attempt": 1,
                    "input_sha256": job.input_sha256,
                    "task_id": "dead_old_tid",
                    "model": job.model,
                }
            ),
            encoding="utf-8",
        )
        seen_calls: list[tuple[str, str]] = []

        def fake_tool(name, args):
            if name == "gemini_list_task_models":
                return {"usable": True, "models": [{"name": "gemini-neon-task", "available": True}]}
            if name == "gemini_task_result":
                seen_calls.append((name, args["task_id"]))
                if args["task_id"] == "dead_old_tid":
                    return {"status": "failed", "error": {"message": "unknown task_id: dead_old_tid"}}
                return {"status": "succeeded", "task_id": args["task_id"], "text": "\\documentclass{standalone}"}
            if name == "gemini_run_task":
                seen_calls.append((name, "new"))
                return {"status": "queued", "task_id": "fresh_tid_2", "model": args["model"]}
            raise AssertionError(f"Unexpected tool {name}")

        transport = WebGeminiTransport(
            lock_path=root / ".lock",
            workers=3,
            min_pace_seconds=0.0,
            upload_spacing=0.0,
            poll_sleep=0.01,
            tool_caller=fake_tool,
        )
        res = transport.run_jobs([job], jobs_root=root / "jobs")
        self.assertIn("\\documentclass{standalone}", res["fig_orphan"]["text"])
        self.assertEqual(
            seen_calls,
            [("gemini_task_result", "dead_old_tid"), ("gemini_run_task", "new"), ("gemini_task_result", "fresh_tid_2")],
        )
        orphans = list(jdir.glob("*.orphaned.json"))
        self.assertEqual(len(orphans), 1)

    def test_web_runner_rate_limit_and_transient_retry_without_burning_attempts(self):
        root = _fresh_dir("rate_limit_and_transient")
        submit_seq = 0

        def fake_tool(name, args):
            nonlocal submit_seq
            if name == "gemini_list_task_models":
                return {"usable": True, "models": [{"name": "gemini-neon-task", "available": True}]}
            if name == "gemini_run_task":
                submit_seq += 1
                if submit_seq == 1:
                    return {"status": "failed", "error": {"message": "UPLOAD_RATE_LIMITED: BardErrorInfo 1095"}}
                if submit_seq == 2:
                    return {"status": "failed", "error": {"message": "Could not find the '任务' mode toggle"}}
                return {"status": "succeeded", "task_id": "ok_3", "text": '{"ok": true}'}
            raise AssertionError(f"Unexpected tool {name}")

        transport = WebGeminiTransport(
            lock_path=root / ".lock",
            workers=3,
            min_pace_seconds=0.0,
            upload_spacing=0.0,
            poll_sleep=0.01,
            rate_limit_backoff=(0.01, 0.02),
            transient_backoff=(0.01, 0.02),
            tool_caller=fake_tool,
        )
        job = TransportJob(
            job_id="rl_test",
            stage="audit",
            input_sha256="d" * 64,
            model="gemini-neon-task",
            prompt="audit",
            files=[],
        )
        # max_attempts=1 proves rate-limit & transient retries do NOT burn validation attempts!
        res = transport.run_jobs([job], jobs_root=root / "jobs", max_attempts=1)
        self.assertEqual(res["rl_test"], {"ok": True})
        self.assertEqual(submit_seq, 3)
        self.assertGreaterEqual(transport._upload_spacing, 45.0)

    def test_tikz_svg_flattener_use_with_single_axis_x_or_y(self):
        from tikz_svg_flattener import flatten_tikz_svg

        raw_svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" '
            'viewBox="0 0 100 80" width="100pt" height="80pt">'
            '<defs><path id="g0" d="M0 0L5 5"/></defs>'
            '<use xlink:href="#g0" x="12.5"/>'
            '<use xlink:href="#g0" y="-3.25"/>'
            '<use xlink:href="#g0"/>'
            '</svg>'
        )
        flat = flatten_tikz_svg(raw_svg, figure_spec={"role": "diagram", "complexity": "simple"})
        self.assertIn('transform="translate(12.5,0)"', flat)
        self.assertIn('transform="translate(0,-3.25)"', flat)
        self.assertNotIn("<use", flat)

    def test_checkpoint_closed_db_clears_ro_wal_shm_files(self):
        import sqlite3

        td = _fresh_dir("wal_checkpoint_cleanup")
        db = td / "bank.sqlite3"
        c = sqlite3.connect(str(db))
        c.execute("PRAGMA journal_mode=WAL")
        c.execute("CREATE TABLE t(x INT)")
        c.execute("INSERT INTO t VALUES (1)")
        c.commit()
        c.close()
        # Simulate mode=ro snapshot opening a WAL-mode DB, which can leave 0-byte -wal / -shm behind
        ro = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
        ro.execute("SELECT COUNT(*) FROM t").fetchone()
        ro.close()
        mod._checkpoint_closed_db(db)
        self.assertFalse((td / "bank.sqlite3-wal").exists())
        self.assertFalse((td / "bank.sqlite3-shm").exists())


if __name__ == "__main__":
    unittest.main()
