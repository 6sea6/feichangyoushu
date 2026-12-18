"""Step 2: Resumable MCP stdio batch runner driving local `gemini-web` MCP (`gemini-neon-task`).

Features:
- Connects to `D:\\agent\\mcp\\gemini-web-mcp` via official MCP stdio protocol.
- Resumable per-batch checkpoint (`batches/<batch_id>/output.json`).
- Polls with `wait_seconds=90` via `gemini_task_result` (never hits 180s client deadline).
- Immediately halts if `blocked=true` (usage limit, auth expiry, IP block).
- Runs native `feichang-math.exe retrieval validate --data-dir <ro_ws>` on every batch immediately.
"""

from __future__ import annotations

import argparse
import asyncio
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

from common import GEMINI_LOCK, WORK, RO as RO_WS, EXE, write, read, wave, cli, lock, exported
from answers import collect, entries_for, answer_sidecar
MCP_PYTHON = Path(r"D:\agent\mcp\gemini-web-mcp\.venv\Scripts\python.exe")

def build_prompt(batch: dict) -> str:
    bid = batch["batch_id"]
    qs = batch["questions"]
    qid_list = ", ".join(f"Q{q['qid']}" for q in qs)
    has_imgs = batch["n_images"] > 0

    img_note = (
        "本批包含原题图 PNG 附件，请逐张仔细核读原题图中的字母、位置关系、标注与网格范围，严禁凭空猜测。"
        if has_imgs
        else "本批均为纯文字题，无题图附件。"
    )
    draw_note = '严禁手写 <svg>。凡作图题或几何解析（含选择/填空/解答）涉及添加辅助线，按规则第4节在插图处放 <!--TIKZ:q实际题号-->（多解法不同辅助线各自独立槽位如 q123_m1、q123_m2），批次顶层 figure_specs 写齐 stem、qid、scope（取源题分问）、kind、role、complexity、description；一题多解仅在难度与步骤相近且不超纲时提供，严禁硬凑。'

    sample_item = json.dumps(
        {
            "qid": qs[0]["qid"],
            "source_key": qs[0]["source_key"],
            "answer_html": "<div class=\"answer-solution\"><p>解：...</p></div>",
        },
        ensure_ascii=False,
    )

    return f"""\
请你作为初中数学教材出版级解题与排版专家，完整阅读附件中的《ANSWER_RULES_V2.md》（体例与原生校验器 0 告警红线）和《questions.md》（批次 `{bid}` 共 {len(qs)} 道题：{qid_list}），逐题独立严谨验算并编写标准答案。

### 本批关键提醒
1. {img_note}
2. {draw_note}
3. **原生校验器 0 告警必检项（务必逐条遵守）**：
   - 选择/填空用 `<div class="answer-key">...</div><div class="answer-solution">...</div>`；解答/综合题只用 `<div class="answer-solution">...</div>`。
   - **每个变量/几何点字母独占一个 `<mi>`**（如 `<mi>A</mi><mi>B</mi>`、`<mi>x</mi><mi>y</mi>`，严禁 `<mi>AB</mi>`、`<mi>xy</mi>`）；仅 `Rt/cm` 等正体缩写可用 `<mi mathvariant="normal">Rt</mi>` 或 `<mtext>Rt</mtext>`。
   - 全文句末**一律使用实心句点 `.`**，**严禁出现空心句号 `。`**！
   - 减号/负号必须用 `<mo>−</mo>`（Unicode U+2212），角度用 `<mn>30</mn><mo>°</mo>`，全等用 `<mo>≌</mo>`，垂直用 `<mo>⊥</mo>`。
   - 单个 `<p>` 非空白字数不超过 120 字；连续化简/因式分解的后续等号行使用 `<p class="calc-step"><math ...><mrow><mo>=</mo>...</mrow></math></p>`。
   - 几何证明题（含 `证明：` 或 `≌`/`∥` 推导）必须将 `∵` 段与 `∴` 段分开独立成段；分式方程必须有独立 `<p>检验：...</p>` 段。
   - 源题若有 `（1）`/`（2）` 及其下 `①`/`②` 分问标号，正文必须完整对应保留，不得遗漏。
   - 严禁出现原始 LaTeX 命令（`\\frac` 等）、HTML `<sup>`/`<sub>`、SVG `<tspan>`，或“本题考查”“解析：”“待审核”等元话术。

### 严格输出格式（极其重要）
**必须且只能**将最终的合法 UTF-8 JSON 对象包裹在**单个 Markdown 代码块（` ```json ` 开头、` ``` ` 结尾）**中输出，严禁裸文本输出 JSON（否则网页端渲染器会解析并吞掉 HTML/MathML 标签）；JSON 字符串内所有双引号严格转义为 `\"`。按原顺序包含全部 {len(qs)} 道题，不要输出任何额外说明文字：
```json
{{
  "batch_id": "{bid}",
  "arm": "mcp_gemini_neon_task",
  "figure_specs": [],\n  "answers": [
    {sample_item}
  ]
}}
```
"""


def blocked(data):
    return data.get("blocked") is True or data.get("status")=="blocked" or (data.get("error") or {}).get("blocked") is True

def parse_tool_json(res) -> dict:
    for block in res.content:
        if getattr(block, "type", None) == "text":
            return json.loads(block.text)
    raise RuntimeError(f"No text content block in MCP result: {res}")


def extract_json_payload(raw_text: str) -> dict:
    text = (raw_text or "").strip()
    if text.startswith("JSON"):
        text = text[4:].strip()
    if text.startswith("```"):
        text = re.sub(r"^```(?:json)?\s*", "", text)
        text = re.sub(r"\s*```$", "", text)
    if not text.startswith("{"):
        m = re.search(r"\{.*\}", text, flags=re.S)
        if m:
            text = m.group(0)
    return json.loads(text)


def validate_batch_native(batch: dict, parsed: dict, exp_by_id: dict) -> dict:
    bid = batch["batch_id"]
    bdir = BATCH_DIR / bid
    rows, figures = entries_for(batch, parsed)
    from answers import SVG_BLOCK
    # Validate the remaining HTML even when a supplied model SVG needs redrawing.
    for row in rows:
        row["answer_html"] = SVG_BLOCK.sub(f'<!--TIKZ:q{row["qid"]}-->',row["answer_html"])
    report_input = answer_sidecar(rows, exp_by_id)
    sc_tmp = bdir / "_tmp_validate_sidecar.json"
    sc_tmp.write_text(
        json.dumps(report_input, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )
    try:
        r = subprocess.run(
            [str(EXE), "retrieval", "validate", "--sidecar", str(sc_tmp), "--data-dir", str(RO_WS)],
            capture_output=True,
            text=True,
            encoding="utf-8",
        )
        if r.returncode != 0:
            return {"ok": False, "error": (r.stderr or r.stdout).strip()}
        rep = json.loads(r.stdout)
        return {
            "ok": bool(rep.get("valid")),
            "entries": rep.get("entries"),
            "warning_counts": rep.get("style_warning_counts") or {},
            "warnings": rep.get("style_warnings") or [],
        }
    finally:
        if sc_tmp.exists():
            sc_tmp.unlink()


def is_batch_done(batch: dict) -> bool:
    out_p = BATCH_DIR / batch["batch_id"] / "output.json"
    if not out_p.is_file():
        return False
    try:
        data = json.loads(out_p.read_text(encoding="utf-8"))
        got = {int(a["qid"]) for a in data.get("answers", [])}
        need = {q["qid"] for q in batch["questions"]}
        return got == need and bool(entries_for(batch,data))
    except Exception:
        return False


async def run_batches(args: argparse.Namespace) -> int:
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client
    manifest = json.loads((BATCH_DIR / "manifest.json").read_text(encoding="utf-8"))
    exported = json.loads((WORK / "exported_1668.json").read_text(encoding="utf-8"))
    exp_by_id = {e["id"]: e for e in exported["entries"]}

    selected_batches = []
    only_set = {bid for arg in args.batches for bid in arg.split(",")} if args.batches else None
    if only_set and only_set - {b["batch_id"] for b in manifest}:
        raise ValueError("Unknown batch ID")
    for b in manifest:
        if only_set is not None and b["batch_id"] not in only_set:
            continue
        if args.wave != "all" and b["wave"] != args.wave:
            continue
        if not args.force and is_batch_done(b):
            print(f"[SKIP] {b['batch_id']} already completed", flush=True)
            continue
        selected_batches.append(b)

    if args.max_batches is not None:
        if args.max_batches < 0:
            raise ValueError("negative --max-batches")
        selected_batches = selected_batches[:args.max_batches]
    if not selected_batches:
        print("All selected batches are already completed!", flush=True)
        return 0

    print(f"Will execute {len(selected_batches)} batch(es) via gemini-web MCP (gemini-neon-task)...", flush=True)

    env = dict(os.environ)
    env["GEMINI_MCP_PROXY"] = "http://127.0.0.1:7890"
    env["GEMINI_MCP_WORKERS"] = "1"
    env["GEMINI_MCP_MIN_INTERVAL"] = "9.0"
    env["PYTHONUTF8"] = "1"
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    params = StdioServerParameters(
        command=r"D:\agent\mcp\gemini-web-mcp\.venv\Scripts\python.exe",
        args=["-m", "gemini_web_mcp", "serve"],
        cwd=r"D:\agent\mcp\gemini-web-mcp",
        env=env,
    )

    completed = 0
    failed = 0
    t_all = time.monotonic()

    async with stdio_client(params) as (reader, writer):
        async with ClientSession(reader, writer) as session:
            await session.initialize()
            m_data = parse_tool_json(await session.call_tool("gemini_list_task_models", {"refresh": False}))
            if blocked(m_data):
                return 10
            if not m_data.get("usable"):
                print("ABORT: Gemini account not usable:", json.dumps(m_data, ensure_ascii=False), flush=True)
                return 3
            ui = m_data.get("usage_info") or {}
            c5 = ui.get("current_5h") or {}
            wk = ui.get("weekly") or {}
            print(
                f"Account ready: status={m_data.get('account_status')} "
                f"5h_rem={c5.get('remaining_credits')} ({c5.get('usage_percentage')}%) "
                f"wk_rem={wk.get('remaining_credits')} ({wk.get('usage_percentage')}%)",
                flush=True,
            )

            for idx, batch in enumerate(selected_batches, 1):
                bid = batch["batch_id"]
                bdir = BATCH_DIR / bid
                prompt = build_prompt(batch)
                files = list(batch["upload_files"])
                t0 = time.monotonic()
                print(
                    f"\n[{idx}/{len(selected_batches)}] START {bid} | q={batch['count']} imgs={batch['n_images']} files={len(files)}",
                    flush=True,
                )

                ok_batch = False
                for attempt in range(1, 3):
                    pending = bdir/"pending_task.json"
                    if pending.exists():
                        data = read(pending)
                    else:
                        run_res = await session.call_tool(
                            "gemini_run_task", {"prompt":prompt,"model":"gemini-neon-task",
                                                "files":files,"wait_seconds":90})
                        data = parse_tool_json(run_res)
                        if data.get("task_id") and data.get("status") in ("queued","running"):
                            write(pending,data)
                    tid = data.get("task_id")

                    while not blocked(data) and data.get("status") in ("queued", "running"):
                        print(
                            f"  [{bid} a{attempt}] running... elapsed={time.monotonic()-t0:.0f}s task_id={tid}",
                            flush=True,
                        )
                        poll_res = await session.call_tool(
                            "gemini_task_result",
                            {"task_id": tid, "wait_seconds": 90},
                        )
                        data = parse_tool_json(poll_res)

                    (bdir / f"raw_attempt_{attempt}.json").write_text(
                        json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8"
                    )

                    pending.unlink(missing_ok=True)
                    # Hard stop on blocked=true (per gemini-web skill!)
                    err = data.get("error") or {}
                    if blocked(data):
                        print(f"HARD STOP: Gemini returned blocked=true on {bid}: {data}", flush=True)
                        return 10

                    if data.get("status") != "succeeded":
                        print(
                            f"  [{bid} a{attempt}] FAILED status={data.get('status')} err={err.get('message', '')[:200]}",
                            flush=True,
                        )
                        continue

                    try:
                        parsed = extract_json_payload(data.get("text") or "")
                    except Exception as ex:
                        print(f"  [{bid} a{attempt}] JSON parse error: {ex}", flush=True)
                        continue

                    try:
                        val = validate_batch_native(batch, parsed, exp_by_id)
                    except (ValueError, KeyError, TypeError) as exc:
                        print(f"Malformed batch {bid}: {exc}", flush=True)
                        continue
                    parsed["_mcp_meta"] = {
                        "batch_id": bid,
                        "attempt": attempt,
                        "task_id": tid,
                        "model": data.get("model"),
                        "ui_model_label": data.get("ui_model_label"),
                        "conversation_id": data.get("conversation_id"),
                        "conversation_url": data.get("conversation_url"),
                        "uploaded_files_count": len(data.get("uploaded_files") or []),
                        "run_seconds": data.get("run_seconds"),
                        "generation_seconds": data.get("generation_seconds"),
                        "native_validate": val,
                    }

                    if not val["ok"]:
                        write(bdir/f"invalid_attempt_{attempt}.json",parsed)
                        print(f"Native validation failed: {val}",flush=True)
                        continue
                    write(bdir/"output.json",parsed)
                    print(f"  [{bid}] DONE; style warnings: {val['warning_counts']}",flush=True)
                    ok_batch = True
                    break

                if ok_batch:
                    completed += 1
                else:
                    failed += 1
                    print(f"  [{bid}] MARKED FAILED after retries.", flush=True)

    print(
        f"\nBatch run finished in {(time.monotonic()-t_all)/60:.1f} min: completed={completed}, failed={failed}",
        flush=True,
    )
    return 0 if failed == 0 else 2


def main() -> None:
    global BATCH_DIR
    ap = cli()
    ap.add_argument("--batches", nargs="+", help="Space- or comma-separated batch IDs")
    ap.add_argument("--force", action="store_true")
    ap.add_argument("--max-batches", type=int)
    args = ap.parse_args()
    directory = wave(args.wave)
    BATCH_DIR = directory / "batches"
    import importlib.util
    if importlib.util.find_spec("mcp") is None:
        if Path(sys.executable).resolve()==MCP_PYTHON.resolve():
            raise RuntimeError("mcp dependency unavailable")
        sys.exit(subprocess.call([MCP_PYTHON, "-B", "-X","utf8",__file__,*sys.argv[1:]]))
    with lock(GEMINI_LOCK):
        try:
            rc = asyncio.run(run_batches(args))
        finally:
            _, figures, reports = collect(directory, complete=False)
            write(directory/"tikz/needed_figures.json",figures)
            write(directory/"neon_run_summary.json",reports)
    sys.exit(rc)

if __name__ == "__main__":
    main()
