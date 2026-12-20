"""Exercise the real orchestration and MCP wrapper with scripted stdio replies."""

from contextlib import asynccontextmanager
import asyncio
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import sys
import time
from types import SimpleNamespace
from unittest.mock import patch
import runpy
from urllib.parse import unquote

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from PIL import Image, ImageDraw

import gemini_client as gc
from gemini_client import GeminiClient, read_json, resolve_mcp_env, write_json
import prompts
from prompts import FENCE
from run_png2svg_loop import (
    compute_dhash64,
    parse_args,
    run_all,
    sha256,
)
import tikz_compiler as tc
from tikz_compiler import (
    PILOT,
    SCRATCH,
    CandidateError,
    close_svgo_daemons,
    compile_round,
    compare_png,
    normalize_svg,
    optimize_svg_bytes,
    trim_svg_1px_fitz,
    trim_svg_viewbox,
    validate_svg,
)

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
\setmathfont{Times New Roman}[range={"002B,"002D,"003D,"0028,"0029,"005B,"005D,"002C,"002E,"003A,"003B,"002F,"003C,"003E,"00B0,"00B1,"00D7,"00F7,"2212,"2264,"2265,"2260,"2248,\minus,\pm,\times,\div,\leq,\geq,\ne,\approx}]
\setmathfont{SimSun}[range={"224C,"2225}]
\setmathrm{Times New Roman}
\usetikzlibrary{patterns}
\begin{document}
\begin{tikzpicture}
\fill[pattern=north east lines] (0,0) rectangle (1,1);
\draw (0,0) rectangle (1,1) node[above right] {$\frac{1}{2}(a+b)\leq c$测};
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


def _test_paths_in(root: Path):
    import tikz_compiler as compiler

    tools = root / "tools"
    tools.mkdir(parents=True, exist_ok=True)
    for exe in ("xelatex.exe", "dvisvgm.exe", "msedge.exe", "mutool.exe", "optimize-svg.mjs"):
        (tools / exe).touch()
    overrides = {key: str(root / "override" / key) for key in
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
            before_texmf = os.environ.get("TEXMFHOME")
            before_temp = os.environ.get("TEMP")
            runtime_env = explicit["configure_runtime"](root / "override-runtime")
            assert runtime_env["TEXMFHOME"] == overrides["TEXMFHOME"]
            assert runtime_env["TEMP"] == str(root / "override-runtime/temp")
            # Zero global os.environ mutation!
            assert os.environ.get("TEXMFHOME") == before_texmf
            assert os.environ.get("TEMP") == before_temp
    print("PASS path_resolution", flush=True)


def _test_drive_env_and_client_contracts(root: Path):
    # 1) Drive env fallback to mcp_config.json + non-clobbering of explicit env vars.
    out_dir = root / "env_out"
    out_dir.mkdir(parents=True, exist_ok=True)
    mcp_cfg = root / "mcp_config.json"
    mcp_cfg.write_text(json.dumps({
        "mcpServers": {
            "gemini-web": {
                "env": {
                    "GEMINI_MCP_PROXY": "http://127.0.0.1:7891",
                    "GEMINI_MCP_DRIVE_REMOTE": "gdrive:gemini_mcp_cache",
                    "GEMINI_MCP_DRIVE_MODE": "always",
                    "GEMINI_MCP_DRIVE_PUBLIC_LINKS": "true",
                }
            }
        }
    }), encoding="utf-8")

    # Fallback activates Drive mode & lowers default MIN_INTERVAL to 7.0
    env1, mode1 = resolve_mcp_env({}, workers=4, output_dir=out_dir, input_roots=[root], mcp_config_path=mcp_cfg)
    assert mode1 == "always"
    assert env1["GEMINI_MCP_DRIVE_REMOTE"] == "gdrive:gemini_mcp_cache"
    assert env1["GEMINI_MCP_DRIVE_MODE"] == "always"
    assert env1["GEMINI_MCP_DRIVE_PUBLIC_LINKS"] == "true"
    assert env1["GEMINI_MCP_MIN_INTERVAL"] == "7.0"
    assert env1["GEMINI_MCP_PROXY"] == "http://127.0.0.1:7891"

    # Explicit env vars are NEVER clobbered
    env2, mode2 = resolve_mcp_env(
        {
            "GEMINI_MCP_PROXY": "http://127.0.0.1:9999",
            "GEMINI_MCP_MIN_INTERVAL": "15.5",
            "GEMINI_MCP_DRIVE_MODE": "off",
        },
        workers=3,
        output_dir=out_dir,
        input_roots=[root],
        mcp_config_path=mcp_cfg,
    )
    assert mode2 == "off"
    assert env2["GEMINI_MCP_PROXY"] == "http://127.0.0.1:9999"
    assert env2["GEMINI_MCP_MIN_INTERVAL"] == "15.5"

    # Missing mcp_config.json fails safe to off + legacy MIN_INTERVAL defaults
    env3, mode3 = resolve_mcp_env(
        {}, workers=3, output_dir=out_dir, input_roots=[root], mcp_config_path=root / "missing_cfg.json"
    )
    assert mode3 == "off" and env3["GEMINI_MCP_MIN_INTERVAL"] == "20.0"
    env4, mode4 = resolve_mcp_env(
        {}, workers=1, output_dir=out_dir, input_roots=[root], mcp_config_path=root / "missing_cfg.json"
    )
    assert mode4 == "off" and env4["GEMINI_MCP_MIN_INTERVAL"] == "12.0"
    assert gc.CONCURRENT_POLL_SLEEP == 1.0

    # 2) prompts.py TNR macro sync & concise R2 continuation contract
    for macro in (r"\minus", r"\pm", r"\times", r"\div", r"\leq", r"\geq", r"\ne", r"\approx"):
        assert macro in prompts.DRAW_CONTRACT, f"Missing {macro} in DRAW_CONTRACT"
        assert macro in prompts.DRAW_CONTINUE_CONTRACT, f"Missing {macro} in DRAW_CONTINUE_CONTRACT"
    r1_p = prompts.drawer(1, 1, None, False, question_text="q", skill_text="s")
    r2_cont = prompts.drawer(1, 2, {"local": {"failure": "err"}}, False)
    r2_fresh = prompts.drawer(1, 2, {"local": {"failure": "err"}}, True, question_text="q", skill_text="s")
    assert prompts.DRAW_CONTRACT in r1_p
    assert prompts.DRAW_CONTRACT not in r2_cont and prompts.DRAW_CONTINUE_CONTRACT in r2_cont
    assert len(r2_cont) < len(r1_p) // 2
    assert prompts.DRAW_CONTRACT in r2_fresh
    print("PASS drive_env_and_prompts", flush=True)


async def _test_upload_mode_checkpoint_and_stagger(root: Path):
    work = root / "wire_compat"
    work.mkdir(parents=True, exist_ok=True)
    png = root / "source.png"

    class CaptureMCP:
        def __init__(self, responses):
            self.responses = list(responses)
            self.calls = []
            self.active = None

        async def call_tool(self, name, arguments):
            self.calls.append((name, dict(arguments)))
            if name == "gemini_run_task":
                self.active = self.responses.pop(0)
                return SimpleNamespace(structured_content={"status": "queued", "task_id": f"t{len(self.calls)}"})
            assert name == "gemini_task_result"
            payload = self.active if self.active is not None else self.responses.pop(0)
            res = payload | {"task_id": arguments["task_id"]}
            self.active = None
            return SimpleNamespace(structured_content=res)

    # A) Wire-only upload_mode + checkpoint backward compat with pre-upgrade journal
    mock = CaptureMCP([
        {
            "status": "succeeded",
            "conversation_id": "c_drive",
            "text": "ok",
            "linked_drive_files": [{"name": "source.png", "url": "https://drive.google.com/file/d/abc/view", "public": False}],
            "upload_routing": {"mode": "drive", "drive_links": 1, "local_files": 0},
        },
        {"status": "succeeded", "conversation_id": "c_resumed", "text": "ok2"},
    ])
    cli = GeminiClient(mock, work, workers=3, drive_mode="always")
    j1 = work / "fresh_drive.json"
    res = await cli.run_task("hi", [png], MODEL, None, pending_path=j1, upload_mode="drive")
    assert res["linked_drive_files"][0]["url"].endswith("/abc/view")
    # Wire received upload_mode="drive", but persisted checkpoint request EXCLUDES upload_mode
    run_args = [args for name, args in mock.calls if name == "gemini_run_task"][0]
    assert run_args["upload_mode"] == "drive"
    saved = read_json(j1)
    assert "upload_mode" not in saved["request"]
    assert saved["linked_drive_files"][0]["name"] == "source.png"
    assert saved["upload_routing"]["drive_links"] == 1

    # Resuming an old-format checkpoint (no upload_mode key) with upload_mode="drive" MUST succeed!
    old_j = work / "old_ckpt.json"
    write_json(old_j, {
        "request": {
            "prompt": "resume me",
            "files": [str(png)],
            "model": MODEL,
            "conversation_id": None,
            "output_dir": str(work),
        },
        "started": time.time(),
        "credit_before": {},
        "response": {"status": "running", "task_id": "t_old"},
    })
    res2 = await cli.run_task("resume me", [png], MODEL, None, pending_path=old_j, upload_mode="drive")
    assert res2["status"] == "succeeded" and res2["conversation_id"] == "c_resumed"

    # B) Stagger bypass on 0-file & Drive-linked calls; 1095 45s ratchet scoped to local uploads only
    cli2 = GeminiClient(mock, work, workers=3, drive_mode="always")
    assert cli2._upload_spacing == 20.0
    assert cli2._uses_local_upload([], None) is False
    assert cli2._uses_local_upload([png], "drive") is False
    assert cli2._uses_local_upload([png], None) is False  # drive_mode="always"
    assert cli2._uses_local_upload([png], "local") is True

    t0 = time.monotonic()
    await cli2._wait_rate_limit_window(has_files=True, local_upload=False, respect_cooldown=False)
    await cli2._wait_rate_limit_window(has_files=True, local_upload=False, respect_cooldown=False)
    assert (time.monotonic() - t0) < 0.5
    assert cli2._next_upload_at == 0.0  # Drive / 0-file never advances upload stagger clock

    # Local 1095 cooldown ratchets _upload_spacing to 45s ONLY for local uploads; Drive calls stay unstaggered
    cli_off = GeminiClient(mock, work, workers=3, drive_mode="off")
    assert cli_off._uses_local_upload([png], None) is True
    assert cli_off._uses_local_upload([png], "drive") is False
    cli_off._rate_limit_until = time.monotonic() + 120.0
    t1 = time.monotonic()
    await cli_off._wait_rate_limit_window(has_files=True, local_upload=False, respect_cooldown=False)
    assert (time.monotonic() - t1) < 0.5
    print("PASS upload_mode_checkpoint_and_stagger", flush=True)


async def _test_judge_only_retry_and_drive_mode(root: Path, run_case_fn):
    # Case 1: Judge + judge_format_fix both return bare "JSON" -> retries ONE fresh independent Judge
    # on the SAME round1/compare.png (0 Round 2 Drawer calls, R1 SVG preserved!).
    bare_json_1 = {"text": "JSON", "status": "succeeded", "conversation_id": "judge_bad_1"}
    bare_json_2 = {"text": "JSON", "status": "succeeded", "conversation_id": "judge_bad_1"}
    good_retry = judge(1, "PASS", 97) | {"conversation_id": "judge_retry_fresh"}
    reqs = await run_case_fn("judge_retry_recover", [drawer(1), bare_json_1, bare_json_2, good_retry], 0, 1)
    assert len(reqs) == 4
    # No Round 2 Drawer call was sent!
    assert sum("复绘 Q1" in r["prompt"] for r in reqs) == 1
    assert reqs[3]["conversation_id"] is None and reqs[3]["files"][0].endswith("compare.png")
    st = read_json(root / "judge_retry_recover/Q1/item_state.json")
    assert len(st["rounds"]) == 1 and st["best_round"] == 1
    assert st["rounds"][0]["judge"]["score_100"] == 97
    assert "judge_first_error" in st["rounds"][0]

    # Case 2: Both independent Judges fail -> stops cleanly at Round 1 (NEVER feeds judge_error to Drawer!)
    bad_r1 = {"text": "JSON", "status": "succeeded", "conversation_id": "j_a"}
    bad_r2 = {"text": "JSON", "status": "succeeded", "conversation_id": "j_b"}
    reqs2 = await run_case_fn("judge_retry_both_fail", [drawer(1), bad_r1, bad_r1, bad_r2, bad_r2], 0, 1)
    assert len(reqs2) == 5
    assert sum("复绘 Q1" in r["prompt"] for r in reqs2) == 1
    st2 = read_json(root / "judge_retry_both_fail/Q1/item_state.json")
    assert len(st2["rounds"]) == 1 and "judge_error" in st2["rounds"][0]

    # Case 3: Drive-enabled client sends upload_mode="drive" on file-bearing Drawer/Judge, omits on 0-file
    drive_work = root / "drive_loop"
    drive_args = parse_args(["--qid", "1", "--png", str(root / "source.png"),
                             "--question", str(root / "question.md"), "--skill", str(root / "skill.md"),
                             "--work-dir", str(drive_work), "--html-out", str(drive_work / "viewer.html")])
    d_mock = FakeMCP([
        drawer(1, "compile error") | {"upload_routing": {"mode": "drive", "drive_links": 1}},
        drawer(2),
        judge(2, "PASS", 96) | {
            "linked_drive_files": [{"name": "compare.png", "url": "https://drive.google.com/file/d/xyz/view", "public": False}],
            "upload_routing": {"mode": "drive", "drive_links": 1},
        },
    ])

    @asynccontextmanager
    async def d_connect(runtime, roots):
        yield GeminiClient(d_mock, runtime, drive_mode="always")

    assert await run_all(drive_args, d_connect, fake_compile) == 0
    assert d_mock.requests[0].get("upload_mode") == "drive"  # R1 Drawer (source.png)
    assert "upload_mode" not in d_mock.requests[1]           # R2 compile-fix Drawer (0 files)
    assert d_mock.requests[2].get("upload_mode") == "drive"  # R2 Judge (compare.png)
    dst = read_json(drive_work / "Q1/item_state.json")
    assert dst["rounds"][1]["tasks"]["judge"]["linked_drive_files"][0]["name"] == "compare.png"
    assert dst["rounds"][1]["tasks"]["judge"]["upload_routing"]["drive_links"] == 1
    print("PASS judge_retry_and_drive_mode", flush=True)


def _test_tikz_fitz_svgo_daemon_and_parallel_edge(root: Path):
    # 1) PyMuPDF 1px trim directly without launching Edge
    padded_svg = (
        b'<svg xmlns="http://www.w3.org/2000/svg" width="100pt" height="80pt" viewBox="0 0 100 80">'
        b'<rect x="20" y="20" width="40" height="30" fill="#000"/></svg>'
    )
    with patch.object(tc, "edge_screenshot", side_effect=AssertionError("Edge must not run for fitz trim")):
        trimmed_svg, did_trim = trim_svg_1px_fitz(padded_svg, folder=root)
    assert did_trim is True
    tvb = validate_svg(trimmed_svg)
    assert 40.5 <= float(tvb[2]) <= 43.0 and 30.5 <= float(tvb[3]) <= 33.0, tvb

    # 1b) detect_math_font_glyph_leaks works even without PyMuPDF (via mutool stext fallback!)
    leak_dir = root / "glyph_leak_check"
    leak_dir.mkdir(parents=True, exist_ok=True)
    leak_tex = re.sub(r'\\setmathfont\{Times New Roman\}\[range=\{"002B[^\n]+\n', "", TEX)
    leak_res = compile_round(98, 1, root / "source.png", leak_tex, leak_dir, root / "rt_leak")
    assert leak_res["svg_ok"] is False and "glyph_font_leaks" in leak_res, leak_res
    assert any("+" in chars or "≤" in chars for chars in leak_res["glyph_font_leaks"].values()), leak_res["glyph_font_leaks"]

    # 2) Persistent SVGO --json-lines daemon reuses same node PID across calls + cleans up
    svgo_dir = root / "svgo_daemon_test"
    svgo_dir.mkdir(parents=True, exist_ok=True)
    sample_svg = normalize_svg(MIXED_SVG)
    env = tc.build_runtime_env(root / "svgo_rt")
    out1, _ = optimize_svg_bytes(sample_svg, svgo_dir, env=env)
    d1 = getattr(tc._SVGO_TLS, "daemon", None)
    assert d1 is not None and d1.proc is not None
    pid1 = d1.proc.pid
    out2, _ = optimize_svg_bytes(sample_svg, svgo_dir, env=env)
    assert d1.proc is not None and d1.proc.pid == pid1
    assert out1 == out2
    close_svgo_daemons()
    assert d1.proc is None

    # 3) compile_round: Edge runs <= 2x when SVGO shrinks bytes, 1x when SVGO isn't smaller,
    #    leaves 0 .edge-profile* dirs, and never mutates os.environ!
    orig_edge = tc.edge_screenshot
    edge_calls = []

    def counting_edge(html, screenshot, profile, width, height, *, env=None):
        edge_calls.append(Path(profile))
        assert Path(profile).parent == screenshot.parent
        assert env is not None and "TEMP" in env
        return orig_edge(html, screenshot, profile, width, height, env=env)

    env_before = dict(os.environ)
    c1 = root / "edge_count_shrink"
    c1.mkdir(parents=True, exist_ok=True)
    with patch.object(tc, "edge_screenshot", side_effect=counting_edge):
        res1 = compile_round(1, 1, root / "source.png", TEX, c1, root / "rt_c1")
    assert res1["svg_ok"] is True and res1["optimization"] == "app_safe_p4"
    assert len(edge_calls) == 2, f"expected 2 Edge renders (raw_trimmed + optimized), got {len(edge_calls)}"
    assert not list(c1.glob(".edge-profile*")), "leftover .edge-profile dir not cleaned up"
    assert dict(os.environ) == env_before

    # When SVGO output is not smaller, Edge render #2 for optimized.svg is skipped -> 1x Edge render!
    edge_calls.clear()
    c2 = root / "edge_count_noshrink"
    c2.mkdir(parents=True, exist_ok=True)
    with patch.object(tc, "edge_screenshot", side_effect=counting_edge), \
         patch.object(tc, "optimize_svg_bytes", side_effect=lambda raw, *a, **kw: (raw + b"   ", 0.01)):
        res2 = compile_round(2, 1, root / "source.png", TEX, c2, root / "rt_c2")
    assert res2["svg_ok"] is True and "not smaller" in res2["optimization"]
    assert len(edge_calls) == 1, f"expected 1 Edge render when SVGO not smaller, got {len(edge_calls)}"
    assert not list(c2.glob(".edge-profile*"))

    # 4) Real parallel compile_round across 2 threads with isolated edge profiles & zero env race
    p1, p2 = root / "par_c1", root / "par_c2"
    p1.mkdir(parents=True, exist_ok=True)
    p2.mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(max_workers=2) as pool:
        f1 = pool.submit(compile_round, 11, 1, root / "source.png", TEX, p1, root / "rt_par")
        f2 = pool.submit(compile_round, 12, 1, root / "source.png", TEX, p2, root / "rt_par")
        r1, r2 = f1.result(), f2.result()
    assert r1["svg_ok"] is True and r2["svg_ok"] is True
    assert not list(p1.glob(".edge-profile*")) and not list(p2.glob(".edge-profile*"))
    close_svgo_daemons()
    print("PASS tikz_fitz_svgo_daemon_and_parallel_edge", flush=True)


async def _test_asset_catalog_tiers(root: Path):
    # Include a space in catalog dir name to verify RFC-compliant file URI percent-encoding.
    cat_dir = root / "asset catalog"
    cat_dir.mkdir(parents=True, exist_ok=True)
    cat_db = cat_dir / "catalog.sqlite"
    cand_svg = cat_dir / "approved_q1.svg"
    cand_svg.write_bytes(normalize_svg(MIXED_SVG))
    cand_tex = cat_dir / "approved_q1.tex"
    cand_tex.write_text("% CATALOG_SEED_MARKER\n" + TEX, encoding="utf-8")

    # Image A (exact match with white scan margin) and Image B (near-identical perceptual dHash, different SHA-256)
    img_a = cat_dir / "src_a.png"
    im_a = Image.new("RGB", (160, 96), "white")
    ImageDraw.Draw(im_a).rectangle((12, 12, 70, 66), outline="black", width=2)
    ImageDraw.Draw(im_a).line((12, 12, 70, 66), fill="black", width=2)
    im_a.save(img_a)

    img_b = cat_dir / "src_b.png"
    im_b = Image.new("RGB", (184, 112), "white")  # extra outer white scan padding + 1px nudge
    im_b.paste(im_a, (14, 10))
    im_b.putpixel((0, 0), (254, 254, 254))
    im_b.save(img_b)

    sha_a = sha256(img_a)
    sha_b = sha256(img_b)
    assert sha_a != sha_b
    dhash_a, ar_a = compute_dhash64(img_a)
    dhash_b, ar_b = compute_dhash64(img_b)
    assert dhash_a == dhash_b and ar_a == ar_b, (dhash_a, dhash_b, ar_a, ar_b)
    # Cross-verify bit-for-bit parity with create-math-data-package/scripts/asset_catalog.py
    pkg_catalog_script = Path("D:/agent/skills/create-math-data-package/scripts/asset_catalog.py")
    if pkg_catalog_script.is_file():
        pkg_cat_ns = runpy.run_path(str(pkg_catalog_script))
        assert pkg_cat_ns["compute_dhash64"](img_a) == (dhash_a, ar_a)
        assert pkg_cat_ns["compute_dhash64"](img_b) == (dhash_b, ar_b)
    cand_sha = sha256(cand_svg)

    conn = sqlite3.connect(cat_db)
    conn.execute("PRAGMA journal_mode=WAL")
    conn.execute(
        "CREATE TABLE assets ("
        "source_sha256 TEXT NOT NULL, mode TEXT NOT NULL, dhash64 TEXT, aspect_ratio REAL, "
        "approved_asset_sha256 TEXT NOT NULL, candidate_path TEXT NOT NULL, tex_source_path TEXT, "
        "processing_receipt_path TEXT, redraw_method TEXT, self_check_notes TEXT, "
        "approval_source TEXT, updated_at TEXT NOT NULL, PRIMARY KEY (source_sha256, mode))"
    )
    conn.execute(
        "INSERT INTO assets VALUES (?, 'svg', ?, ?, ?, ?, ?, NULL, 'latex', 'PASS 98', 'neon-auto-pipeline', '2026-12-20T00:00:00Z')",
        (sha_a, dhash_a, ar_a, cand_sha, str(cand_svg), str(cand_tex)),
    )
    conn.commit()
    conn.close()

    # Tier 1: exact SHA-256 reuses approved SVG + TeX with 0 Gemini calls!
    w_exact = root / "cat_exact"
    args_exact = parse_args([
        "--qid", "1", "--png", str(img_a), "--question", str(root / "question.md"),
        "--skill", str(root / "skill.md"), "--work-dir", str(w_exact),
        "--html-out", str(w_exact / "viewer.html"), "--asset-catalog", str(cat_db),
    ])

    @asynccontextmanager
    async def fail_connect(runtime, roots):
        raise AssertionError("Exact catalog hit must NOT connect to Gemini MCP")
        yield  # pragma: no cover

    assert await run_all(args_exact, fail_connect, fake_compile) == 0
    assert (w_exact / "final/Q1.svg").read_bytes() == cand_svg.read_bytes()
    assert (w_exact / "final/Q1.tex").read_text(encoding="utf-8") == cand_tex.read_text(encoding="utf-8")
    summary_exact = read_json(w_exact / "run_summary.json")
    assert summary_exact["catalog_reused_count"] == 1 and summary_exact["vector_count"] == 1
    assert_links(w_exact / "viewer.html")

    # Tier 2: perceptual dHash match NEVER blind-approves — seeds anchor_tex_text & runs full Drawer + Judge!
    w_seed = root / "cat_seed"
    args_seed = parse_args([
        "--qid", "1", "--png", str(img_b), "--question", str(root / "question.md"),
        "--skill", str(root / "skill.md"), "--work-dir", str(w_seed),
        "--html-out", str(w_seed / "viewer.html"), "--asset-catalog", str(cat_db),
    ])
    mock_seed = FakeMCP([drawer(1), judge(1, "PASS", 96)])

    @asynccontextmanager
    async def seed_connect(runtime, roots):
        yield GeminiClient(mock_seed, runtime)

    assert await run_all(args_seed, seed_connect, fake_compile) == 0
    assert len(mock_seed.requests) == 2
    assert "CATALOG_SEED_MARKER" in mock_seed.requests[0]["prompt"]
    st_seed = read_json(w_seed / "Q1/item_state.json")
    assert st_seed["catalog_seed"]["tier"] == "perceptual_seed" and st_seed["best_round"] == 1
    assert "catalog_reused" not in st_seed
    print("PASS asset_catalog_tiers", flush=True)


async def _run_all_offline_tests():
    _test_paths_in(ROOT)
    _test_drive_env_and_client_contracts(ROOT)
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
    await _test_upload_mode_checkpoint_and_stagger(ROOT)
    _test_tikz_fitz_svgo_daemon_and_parallel_edge(ROOT)
    await _test_asset_catalog_tiers(ROOT)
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
    await _test_judge_only_retry_and_drive_mode(ROOT, run_case)
    old_backoff = gc.TRANSIENT_BACKOFF
    old_rl_backoff = gc.RATE_LIMIT_BACKOFF
    gc.TRANSIENT_BACKOFF = (0, 0)
    gc.RATE_LIMIT_BACKOFF = (0, 0)
    try:
        flake = {"status": "failed", "error": {"type": "generation_failed", "blocked": False,
                 "message": "Could not find the '任务' (Task) mode toggle on gemini.google.com/app"}}
        picker_flake = {"status": "failed", "error": {"type": "generation_failed", "blocked": False,
                        "message": "MODEL_PICKER_UNAVAILABLE: picker did not hydrate"}}
        requests = await run_case("transient_ui_retry", [flake, drawer(1), picker_flake, judge(1, "PASS", 97)], 0, 1)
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
    # PARALLEL local compilation (no global compile_lock!), and global exit-10 hard stop.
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
                time.sleep(0.08)
                return fake_compile(qid, number, png, text, folder, runtime)
            finally:
                with compile_guard:
                    compile_active -= 1

        c_mock = ConcurrentMockMCP()

        @asynccontextmanager
        async def c_connect(runtime, roots, *, workers=1):
            assert workers == 3
            yield GeminiClient(c_mock, runtime, workers=workers, drive_mode="always")

        c_work = ROOT / "concurrent_3way"
        c_html = c_work / "viewer.html"
        c_args = parse_args(["--manifest", str(manifest_path), "--work-dir", str(c_work),
                             "--html-out", str(c_html), "--concurrency", "3"])
        assert await run_all(c_args, c_connect, tracked_compile) == 0
        assert c_mock.max_inflight == 3, f"expected 3 concurrent tasks, got {c_mock.max_inflight}"
        assert max_compile_active >= 2, f"expected parallel compilation without global compile_lock, got {max_compile_active}"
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
            yield GeminiClient(b_mock, runtime, workers=workers, drive_mode="always")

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


def test_png2svg_full_offline_suite():
    """Pytest entrypoint running the full offline suite cleanly under F: scratch (zero C: writes)."""
    global ROOT
    saved_root = ROOT
    target = (PILOT / f"offline_test_pytest_{os.getpid()}_{time.time_ns()}").resolve()
    assert target.is_relative_to(SCRATCH.resolve()), "Offline fixture must stay under scratch"
    target.mkdir(parents=True)
    ROOT = target
    try:
        asyncio.run(_run_all_offline_tests())
    finally:
        close_svgo_daemons()
        ROOT = saved_root
        shutil.rmtree(target, ignore_errors=True)


if __name__ == "__main__":
    target = ROOT.resolve()
    assert target.parent == PILOT.resolve() and target.name == "offline_test"
    if target.exists():
        raise SystemExit(f"Offline fixture already exists: {target}")
    if not target.is_relative_to(SCRATCH.resolve()):
        raise SystemExit("Offline fixture must stay under scratch")
    target.mkdir(parents=True)
    os.environ["PYTHONDONTWRITEBYTECODE"] = "1"
    try:
        asyncio.run(_run_all_offline_tests())
    finally:
        close_svgo_daemons()
    shutil.rmtree(target)
