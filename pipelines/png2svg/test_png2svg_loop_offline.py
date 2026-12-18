"""Exercise the real orchestration and MCP wrapper with scripted stdio replies."""

from contextlib import asynccontextmanager
import asyncio
import json
import os
from pathlib import Path
import re
import shutil
import sys
from types import SimpleNamespace
from unittest.mock import patch
import runpy
from urllib.parse import unquote

sys.dont_write_bytecode = True
from PIL import Image, ImageDraw

from gemini_client import GeminiClient, read_json
from prompts import FENCE
from run_png2svg_loop import parse_args, run_all
from tikz_compiler import PILOT, CandidateError, compile_round, compare_png, normalize_svg, trim_svg_viewbox, validate_svg

ROOT = PILOT / "offline_test"
MODEL = "gemini-neon-task"
TEX = r"""\documentclass[tikz,border=3pt]{standalone}
\usepackage{amsmath}
\usepackage{fontspec}
\usepackage{xeCJK}
\usepackage{unicode-math}
\setmainfont{Times New Roman}
\setCJKmainfont{SimSun}
\setmathfont{latinmodern-math.otf}
\setmathfont{Times New Roman}[range=up/{latin,Latin,num}]
\setmathfont{Times New Roman Italic}[range=it/{latin,Latin}->up]
\setmathfont{Times New Roman}[range={"002B,"002D,"003D,"0028,"0029,"005B,"005D,"002C,"002E,"003A,"003B,"002F,"003C,"003E,"00B0,"00B1,"00D7,"00F7,"2212,"2264,"2265,"2260,"2248}]
\setmathfont{SimSun}[range={"224C,"2225}]
\setmathrm{Times New Roman}
\usetikzlibrary{patterns}
\begin{document}
\begin{tikzpicture}
\fill[pattern=north east lines] (0,0) rectangle (1,1);
\draw (0,0) rectangle (1,1) node[above right] {$\frac{1}{2}(a+b)$测};
\end{tikzpicture}
\end{document}
"""
MIXED_SVG = b"""<svg xmlns="http://www.w3.org/2000/svg" width="80px" height="48pt" viewBox="0 0 80 48">
<defs><path id="a" d="M0 0H80V48Z"/></defs><use href="#a"/></svg>"""


def fake_compile(qid, number, png, text, folder, runtime):
    (folder / "figure.tex").write_text(text, encoding="utf-8")
    if text == "compile error":
        compare_png(qid, number, png, folder)
        return {"compile_ok": False, "svg_ok": False, "failure": "figure.tex:7: Undefined control sequence."}
    (folder / "figure.svg").write_bytes(normalize_svg(MIXED_SVG))
    with Image.open(png) as image:
        picture = image.copy()
    picture.save(folder / "rendered.png")
    compare_png(qid, number, png, folder, picture)
    return {"compile_ok": True, "svg_ok": True, "final_svg_bytes": (folder / "figure.svg").stat().st_size}


def drawer(number, text=TEX):
    return {"text": text, "conversation_id": "drawer", "status": "succeeded", "number": number}


def judge(number, verdict, score):
    data = {"qid": 1, "round": number, "verdict": verdict, "needs_revision": verdict != "PASS",
            "score_100": score, "summary_zh": "测试结果",
            "source_corrections": ["原图微斜与子图基线不平已自动拉平对齐"],
            "fatal_errors": ["漏弧"] if verdict == "FAIL" else [],
            "visual_diffs": [], "fix_instructions": ["补齐缺陷"] if verdict != "PASS" else []}
    return {"text": f"{FENCE}json\n{json.dumps(data)}\n{FENCE}", "status": "succeeded",
            "conversation_id": f"judge{number}"}


class FakeMCP:
    def __init__(self, responses):
        self.responses = list(responses)
        self.requests = []
        self.active = None

    async def call_tool(self, name, arguments):
        if name == "gemini_list_task_models":
            assert arguments == {"refresh": False}
            payload = {"status": "succeeded", "usable": True, "models": [{"name": MODEL, "available": True}]}
        elif name == "gemini_run_task":
            assert self.active is None
            self.requests.append(arguments)
            self.active = self.responses.pop(0)
            payload = {"status": "queued", "task_id": str(len(self.requests))}
        else:
            assert name == "gemini_task_result" and arguments["task_id"] == str(len(self.requests))
            payload = self.active | {"task_id": arguments["task_id"]}
            self.active = None
        return SimpleNamespace(structured_content=payload)


def assert_links(html):
    data = json.loads(re.search(r'<script id="data" type="application/json">(.*?)</script>',
                                html.read_text(encoding="utf-8"), re.S)[1])

    def walk(value):
        if isinstance(value, dict):
            if "url" in value:
                assert (html.parent / unquote(value["url"])).is_file(), value["url"]
            for child in value.values():
                walk(child)
        elif isinstance(value, list):
            for entry in value:
                walk(entry)
    walk(data)
    assert data["items"]


async def run_case(name, answers, expected_status, chosen=None, real=False, resume=False):
    work = ROOT / name
    html = work / "viewer.html"
    args = parse_args(["--qid", "1", "--png", str(ROOT / "source.png"),
                       "--question", str(ROOT / "question.md"), "--skill", str(ROOT / "skill.md"),
                       "--work-dir", str(work), "--html-out", str(html)])
    mock = FakeMCP(answers)

    @asynccontextmanager
    async def connect(runtime, roots):
        assert runtime.is_relative_to(ROOT)
        yield GeminiClient(mock, runtime)

    implementation = compile_round if real else fake_compile
    code = await run_all(args, connect, implementation)
    assert code == expected_status
    assert not mock.responses
    state = read_json(work / "Q1/item_state.json")
    assert state["best_round"] == chosen
    assert state["complete"] is (code == 0)
    assert_links(html)
    if chosen:
        assert (work / "final/Q1.svg").read_bytes() == (work / f"Q1/round{chosen}/figure.svg").read_bytes()
        assert (work / "final/Q1.tex").read_bytes() == (work / f"Q1/round{chosen}/figure.tex").read_bytes()
    if resume:
        previous_count = len(mock.requests)
        assert await run_all(args, connect, implementation) == expected_status
        assert len(mock.requests) == previous_count
    print(f"PASS {name}", flush=True)
    return mock.requests


def test_paths():
    import tikz_compiler as compiler

    tools = ROOT / "tools"
    tools.mkdir()
    for exe in ("xelatex.exe", "dvisvgm.exe", "msedge.exe", "mutool.exe", "optimize-svg.mjs"):
        (tools / exe).touch()
    overrides = {key: str(ROOT / "override" / key) for key in
                 ("TEX_BIN", "EDGE", "MUTOOL", "TEXMFHOME", "OPTIMIZER", "PILOT")}
    def discover(exe):
        return str(tools / exe)

    with patch.dict(os.environ, {f"PNG2SVG_{key}": "" for key in overrides}):
        with patch.object(shutil, "which", return_value=None):
            legacy = runpy.run_path(compiler.__file__)
            assert legacy["MUTOOL"].is_relative_to(compiler.T95)
            assert legacy["TEXMFHOME"] == compiler.T95 / "texmf"
            assert legacy["PILOT"] == compiler.SCRATCH / "t96_auto_loop_pilot"
        with patch.object(shutil, "which", side_effect=discover):
            auto = runpy.run_path(compiler.__file__)
            assert auto["TEX_BIN"] == tools
            assert [auto[k].name for k in ("EDGE", "MUTOOL", "OPTIMIZER")] == [
                "msedge.exe", "mutool.exe", "optimize-svg.mjs"]
            (tools / "dvisvgm.exe").unlink()
            assert auto["_tex_bin"]() == legacy["TEX_BIN"]
            os.environ.update({f"PNG2SVG_{k}": v for k, v in overrides.items()})
            explicit = runpy.run_path(compiler.__file__)
            assert all(explicit[k] == Path(v) for k, v in overrides.items())
            explicit["configure_runtime"](ROOT / "override-runtime")
            assert os.environ["TEXMFHOME"] == overrides["TEXMFHOME"]
    print("PASS path_resolution", flush=True)


async def tests():
    test_paths()
    png = Image.new("RGB", (160, 96), "white")
    ImageDraw.Draw(png).rectangle((12, 12, 70, 66), outline="black")
    png.save(ROOT / "source.png")
    for name in ("question.md", "skill.md"):
        (ROOT / name).write_text("测试", encoding="utf-8")
    fixed = normalize_svg(MIXED_SVG)
    assert b'width="80pt"' in fixed and b'height="48pt"' in fixed and b"<text" not in fixed
    validate_svg(fixed)
    padded_raster = Image.new("RGB", (800, 480), "white")
    ImageDraw.Draw(padded_raster).rectangle((100, 100, 700, 380), fill="black")
    trimmed_svg, trimmed_ok = trim_svg_viewbox(fixed, validate_svg(fixed), padded_raster)
    assert trimmed_ok is True
    tvb = validate_svg(trimmed_svg)
    assert abs(float(tvb[2]) - 61.5) < 0.3 and abs(float(tvb[3]) - 29.5) < 0.3, tvb
    for bad in (fixed.replace(b'href="#a"', b'href="https://example.com/a"'),
                fixed.replace(b'href="#a"', b'href="#missing"'),
                fixed.replace(b"</svg>", b"<text>oops</text></svg>"),
                fixed.replace(b"</svg>", b'<path fill="url(https://example.com)" d="M0 0"/></svg>')):
        try:
            validate_svg(bad)
        except CandidateError:
            continue
        raise AssertionError("Unsafe SVG passed")
    requests = await run_case("early_stop_real_edge", [drawer(1), judge(1, "PASS", 98)], 0, 1, real=True, resume=True)
    assert len(requests) == 2 and requests[1]["conversation_id"] is None
    assert len(requests[0]["files"]) == 1 and requests[0]["files"][0].endswith("source.png")
    assert len(requests[1]["files"]) == 1 and requests[1]["files"][0].endswith("compare.png")
    assert "扫描歪斜与对齐纠偏" in requests[0]["prompt"] and "出版级字号与字重标准" in requests[0]["prompt"]
    assert "11–13 pt" in requests[0]["prompt"] and "自动将外围白边紧裁至 1 px" in requests[0]["prompt"]
    assert "可比选项线稿使用" not in requests[0]["prompt"]
    assert "latinmodern-math.otf" in requests[0]["prompt"]
    assert "题干资料" in requests[0]["prompt"] and "LaTeX/TikZ 绘图规范" in requests[0]["prompt"]
    assert "source_corrections" in requests[1]["prompt"] and "字号与字重双向硬核对" in requests[1]["prompt"]
    assert "自动紧裁外围白边至 1 px" in requests[1]["prompt"] and "防裁切与内部间距构图 10" in requests[1]["prompt"]
    assert "题干资料" in requests[1]["prompt"]
    # Verify compare_png trims pure-white scan margin on display copy without mutating source.png on disk
    src_before = (ROOT / "source.png").read_bytes()
    from tikz_compiler import _trim_display_white_margin
    trimmed_disp = _trim_display_white_margin(Image.open(ROOT / "source.png"))
    assert trimmed_disp.size[0] < 160 and trimmed_disp.size[1] < 96, trimmed_disp.size
    assert (ROOT / "source.png").read_bytes() == src_before
    # Verify real compile rejects Computer Modern math fallback deterministically
    cm_dir = ROOT / "cm_reject"
    cm_dir.mkdir()
    cm_tex = "\\documentclass[tikz,border=3pt]{standalone}\n\\begin{document}\n\\begin{tikzpicture}\\node{$a+1$};\\end{tikzpicture}\n\\end{document}\n"
    cm_res = compile_round(99, 1, ROOT / "source.png", cm_tex, cm_dir, ROOT / "early_stop_real_edge/runtime")
    assert cm_res["svg_ok"] is False and "Computer Modern" in cm_res.get("failure", ""), cm_res
    requests = await run_case("compiler_and_visual_feedback",
                              [drawer(1, "compile error"), drawer(2), judge(2, "MINOR_FIXABLE", 86),
                               drawer(3), judge(3, "PASS", 95)], 0, 3)
    assert "figure.tex:7" in requests[1]["prompt"] and "补齐缺陷" in requests[3]["prompt"]
    assert [request["conversation_id"] for request in requests] == [None, "drawer", None, "drawer", None]
    assert [len(request["files"]) for request in requests] == [1, 0, 1, 1, 1]
    assert requests[3]["files"][0].endswith("compare.png")
    await run_case("best_candidate", [drawer(1), judge(1, "FAIL", 80), drawer(2), judge(2, "MINOR_FIXABLE", 90),
                                      drawer(3), judge(3, "FAIL", 91)], 0, 2)
    requests = await run_case("blocked", [drawer(1), {"status": "failed", "blocked": True}], 10, resume=True)
    assert len(requests) == 2 and (ROOT / "blocked/Q1/round1/judge.json").is_file()
    bad_judge = {"text": "格式不对", "status": "succeeded", "conversation_id": "judge1"}
    requests = await run_case("json_repair", [drawer(1), bad_judge, judge(1, "PASS", 94)], 0, 1)
    assert len(requests) == 3 and requests[2]["conversation_id"] == "judge1"
    import gemini_client as gc
    old_backoff = gc.TRANSIENT_BACKOFF
    old_rl_backoff = gc.RATE_LIMIT_BACKOFF
    gc.TRANSIENT_BACKOFF = (0, 0)
    gc.RATE_LIMIT_BACKOFF = (0, 0)
    try:
        flake = {"status": "failed", "error": {"type": "generation_failed", "blocked": False,
                 "message": "Could not find the '任务' (Task) mode toggle on gemini.google.com/app"}}
        requests = await run_case("transient_ui_retry", [flake, drawer(1), flake, judge(1, "PASS", 97)], 0, 1)
        assert len(requests) == 4 and requests[1]["conversation_id"] is None and requests[3]["conversation_id"] is None
        rl = {"status": "failed", "error": {"type": "generation_failed", "blocked": False,
              "message": "UPLOAD_RATE_LIMITED: Gemini ProcessFile RESOURCE_EXHAUSTED (BardErrorInfo 1095)"}}
        requests = await run_case("upload_rl_recover", [rl, drawer(1), rl, judge(1, "PASS", 96)], 0, 1)
        assert len(requests) == 4
        requests = await run_case("upload_rl_hard_stop", [rl, rl, rl], 10, resume=True)
        assert len(requests) == 3 and (ROOT / "upload_rl_hard_stop/blocked.json").is_file()
    finally:
        gc.TRANSIENT_BACKOFF = old_backoff
        gc.RATE_LIMIT_BACKOFF = old_rl_backoff

    # 3-way concurrency offline test: prove true 3x overlap, zero cross-question mixup,
    # serialized local compile_lock, and global exit-10 hard stop.
    old_poll = gc.CONCURRENT_POLL_SLEEP
    gc.CONCURRENT_POLL_SLEEP = 0.01
    try:
        manifest = [
            {"qid": qid, "png_path": str(ROOT / "source.png"),
             "question_md_path": str(ROOT / "question.md"), "skill_md_path": str(ROOT / "skill.md"),
             "desc": f"Concurrent Q{qid}"}
            for qid in (101, 102, 103, 104, 105)
        ]
        manifest_path = ROOT / "concurrent_manifest.json"
        manifest_path.write_text(json.dumps(manifest), encoding="utf-8")

        class ConcurrentMockMCP:
            def __init__(self, fail_qid=None):
                self.fail_qid = fail_qid
                self.tasks = {}
                self.seq = 0
                self.inflight = set()
                self.max_inflight = 0

            async def call_tool(self, name, arguments):
                if name == "gemini_list_task_models":
                    return SimpleNamespace(structured_content={
                        "status": "succeeded", "usable": True, "models": [{"name": MODEL, "available": True}]
                    })
                if name == "gemini_run_task":
                    self.seq += 1
                    tid = f"t{self.seq}"
                    prompt = arguments["prompt"]
                    is_judge = "审校员" in prompt
                    m = re.search(r'"qid":\s*(\d+)' if is_judge else r"复绘 Q(\d+)", prompt)
                    qid = int(m[1])
                    self.tasks[tid] = {"qid": qid, "is_judge": is_judge, "polls": 0}
                    self.inflight.add(tid)
                    self.max_inflight = max(self.max_inflight, len(self.inflight))
                    return SimpleNamespace(structured_content={"status": "running", "task_id": tid})
                assert name == "gemini_task_result" and arguments["wait_seconds"] == 0
                tid = arguments["task_id"]
                info = self.tasks[tid]
                info["polls"] += 1
                if info["polls"] < 2:
                    return SimpleNamespace(structured_content={"status": "running", "task_id": tid})
                self.inflight.discard(tid)
                qid = info["qid"]
                if self.fail_qid == qid:
                    return SimpleNamespace(structured_content={"status": "failed", "blocked": True, "task_id": tid,
                                                               "error": {"message": "account limit", "blocked": True}})
                if info["is_judge"]:
                    data = {"qid": qid, "round": 1, "verdict": "PASS", "needs_revision": False,
                            "score_100": 95, "summary_zh": f"Q{qid} 通过", "source_corrections": [],
                            "fatal_errors": [], "visual_diffs": [], "fix_instructions": []}
                    return SimpleNamespace(structured_content={
                        "status": "succeeded", "task_id": tid, "conversation_id": f"judge_{qid}",
                        "text": f"{FENCE}json\n{json.dumps(data, ensure_ascii=False)}\n{FENCE}",
                    })
                return SimpleNamespace(structured_content={
                    "status": "succeeded", "task_id": tid, "conversation_id": f"drawer_{qid}",
                    "text": TEX,
                })

        compile_active = 0
        max_compile_active = 0
        import threading
        compile_guard = threading.Lock()

        def tracked_compile(qid, number, png, text, folder, runtime):
            nonlocal compile_active, max_compile_active
            with compile_guard:
                compile_active += 1
                max_compile_active = max(max_compile_active, compile_active)
            try:
                import time as _t
                _t.sleep(0.02)
                return fake_compile(qid, number, png, text, folder, runtime)
            finally:
                with compile_guard:
                    compile_active -= 1

        c_mock = ConcurrentMockMCP()

        @asynccontextmanager
        async def c_connect(runtime, roots, *, workers=1):
            assert workers == 3
            cli = GeminiClient(c_mock, runtime, workers=workers)
            cli._upload_spacing = 0.0
            yield cli

        c_work = ROOT / "concurrent_3way"
        c_html = c_work / "viewer.html"
        c_args = parse_args(["--manifest", str(manifest_path), "--work-dir", str(c_work),
                             "--html-out", str(c_html), "--concurrency", "3"])
        assert await run_all(c_args, c_connect, tracked_compile) == 0
        assert c_mock.max_inflight == 3, f"expected 3 concurrent tasks, got {c_mock.max_inflight}"
        assert max_compile_active == 1, f"expected serialized compile, got {max_compile_active}"
        for qid in (101, 102, 103, 104, 105):
            st = read_json(c_work / f"Q{qid}/item_state.json")
            assert st["complete"] and st["best_round"] == 1
            assert st["drawer_conversation"] == f"drawer_{qid}"
            assert st["rounds"][0]["judge"]["qid"] == qid
            assert (c_work / f"final/Q{qid}.svg").is_file()
        assert_links(c_html)
        print("PASS concurrent_3way", flush=True)

        # Global blocked stop under 3-way concurrency
        b_mock = ConcurrentMockMCP(fail_qid=102)

        @asynccontextmanager
        async def b_connect(runtime, roots, *, workers=1):
            cli = GeminiClient(b_mock, runtime, workers=workers)
            cli._upload_spacing = 0.0
            yield cli

        b_work = ROOT / "concurrent_blocked"
        b_args = parse_args(["--manifest", str(manifest_path), "--work-dir", str(b_work),
                             "--html-out", str(b_work / "viewer.html"), "--concurrency", "3"])
        assert await run_all(b_args, b_connect, tracked_compile) == 10
        assert (b_work / "blocked.json").is_file()
        # Q104/Q105 must never have started once blocked triggered
        assert not (b_work / "Q105/round1").exists()
        print("PASS concurrent_blocked", flush=True)
    finally:
        gc.CONCURRENT_POLL_SLEEP = old_poll


if __name__ == "__main__":
    target = ROOT.resolve()
    assert target.parent == PILOT.resolve() and target.name == "offline_test"
    if target.exists():
        raise SystemExit(f"Offline fixture already exists: {target}")
    from tikz_compiler import SCRATCH
    if not target.is_relative_to(SCRATCH.resolve()):
        raise SystemExit("Offline fixture must stay under scratch")
    target.mkdir(parents=True)
    os.environ["PYTHONDONTWRITEBYTECODE"] = "1"
    asyncio.run(tests())
    shutil.rmtree(target)
