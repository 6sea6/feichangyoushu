"""Step 3b: Web Gemini (gemini-neon-task) slim V2 classification runner + deterministic hydration.

Sends compact batches (up to 25 text Qs or <=7 PNGs/batch) with preflight OCR/metadata warnings
to local gemini-web-mcp (single-channel lock, hard stop on blocked=true), deterministically
hydrates verbatim answer_html + 5 binding hashes, validates via native feichang-math.exe, and
writes standard waves/<w>/classify/outputs/shard_1..K.json.
"""
from __future__ import annotations

import asyncio
import importlib.util
import os
import re
import subprocess
import sys
import time
from pathlib import Path
from PIL import Image

from common import *
from math_text import html_to_readable

MCP_PYTHON = Path(r"D:\agent\mcp\gemini-web-mcp\.venv\Scripts\python.exe")
SVG_BLOCK_RE = re.compile(r"<svg\b[^>]*>.*?</svg\s*>", re.I | re.S)
VALID_GOALS = {
    "find_length", "find_angle", "find_area", "find_coordinate", "find_perimeter",
    "prove", "construct", "min_path", "min_perimeter", "min_area", "max",
    "recognize", "judge_true_false", "definition", "recall_properties",
    "factor", "factor_identity", "calculate", "parameter", "domain", "model",
}
VALID_INTENTS = {
    "perpendicular_property", "angle_property", "angle_test", "hl",
    "congruence_test", "isosceles_property", "parallelogram_property", "parallelogram_test",
}


def blocked(data: dict) -> bool:
    return (
        data.get("blocked") is True
        or data.get("status") == "blocked"
        or (data.get("error") or {}).get("blocked") is True
    )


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


def load_vocab() -> tuple[set[str], dict[str, str]]:
    nodes = {n["id"] for n in read(WORK / "curriculum_nodes_all.json")}
    raw_models = read(PROJECT / "content/retrieval.models.seed.json")
    mlist = raw_models if isinstance(raw_models, list) else raw_models.get("models", [])
    models = {m["id"]: m.get("domain", "mixed") for m in mlist}
    return nodes, models


def pack_classify_batches(w: Path, text_limit: int = 25, img_limit: int = 7) -> list[dict]:
    shard_files = read(w / "classify/shards_index.json")
    all_items: list[dict] = []
    for sf in shard_files:
        for it in read(w / "classify/shards" / sf)["items"]:
            all_items.append({**it, "_shard": sf})

    pf_map: dict[int, dict] = {}
    pf_path = w / "preflight_audit.json"
    if pf_path.exists():
        pf = read(pf_path)
        for x in pf.get("hard_items", []) + pf.get("soft_items", []):
            pf_map[int(x["qid"])] = x

    broot = w / "classify/neon_batches"
    broot.mkdir(parents=True, exist_ok=True)
    text_items = [it for it in all_items if not it.get("approved_images") and not it.get("tikz_png")]
    img_items = [it for it in all_items if it.get("approved_images") or it.get("tikz_png")]

    groups: list[tuple[str, list[dict]]] = []
    for i in range(0, len(text_items), text_limit):
        groups.append(("text", text_items[i : i + text_limit]))

    cur: list[dict] = []
    cur_imgs = 0
    for it in img_items:
        n = len(it.get("approved_images") or []) + (1 if it.get("tikz_png") else 0)
        if cur and (cur_imgs + n > img_limit or len(cur) >= 8):
            groups.append(("img", cur))
            cur, cur_imgs = [], 0
        cur.append(it)
        cur_imgs += n
    if cur:
        groups.append(("img", cur))

    manifest = []
    for idx, (kind, grp) in enumerate(groups, 1):
        bid = f"cb{idx:03d}_{kind}"
        bdir = broot / bid
        bdir.mkdir(parents=True, exist_ok=True)
        files = [PIPE / "CLASSIFY_GUIDE_V2.md"]
        lines = [f"# {w.name} V2 极简分类批次 {bid}（共 {len(grp)} 题）"]
        qids = []
        for it in grp:
            qid = int(it["qid"])
            qids.append(qid)
            img_names = []
            for j, ap in enumerate(it.get("approved_images") or [], 1):
                src = Path(ap)
                out = bdir / f"Q{qid}_orig_{j}.png"
                if src.suffix.lower() == ".svg":
                    png_src = WORK / "svg_png" / (src.stem + ".png")
                    out.write_bytes(png_src.read_bytes())
                else:
                    with Image.open(src) as im:
                        im.save(out, "PNG")
                files.append(out)
                img_names.append(out.name)
            if it.get("tikz_png"):
                out = bdir / f"Q{qid}_tikz.png"
                out.write_bytes(Path(it["tikz_png"]).read_bytes())
                files.append(out)
                img_names.append(out.name)

            pf = pf_map.get(qid)
            pf_note = ""
            if pf and (pf.get("hard_flags") or pf.get("soft_flags")):
                pf_note = "预检提示：" + "；".join(pf.get("hard_flags", []) + pf.get("soft_flags", []))

            ans_clean = html_to_readable(it["answer_html"])
            pages_txt = "\n".join(html_to_readable(pg["html"]) for pg in it["pages"])
            lines.extend([
                f"## Q{qid} | {it['question_type']} | {it['source_key']}",
                f"章节/课时：{it['chapter']} / {it['lesson']} | 初始domain：{it['domain']} | 建议分问：{json.dumps(it['required_scopes_hint'], ensure_ascii=False)}",
                f"附图：{', '.join(img_names) or '无'}" + (f" | {pf_note}" if pf_note else ""),
                f"题干：{pages_txt}",
                f"标准解析：{ans_clean}",
            ])
        md_path = bdir / "classify_input.md"
        md_path.write_text("\n\n".join(lines), encoding="utf8")
        files.append(md_path)
        assert len(files) <= 10, f"{bid} has {len(files)} upload files (>10)"
        manifest.append({
            "batch_id": bid,
            "kind": kind,
            "qids": qids,
            "count": len(qids),
            "n_images": len(files) - 2,
            "upload_files": [str(f) for f in files],
        })
    write(broot / "manifest.json", manifest)
    return manifest


def build_prompt(batch: dict, wave_name: str) -> str:
    bid = batch["batch_id"]
    qlist = ", ".join(f"Q{q}" for q in batch["qids"])
    img_note = "本批含原题图/渲染图 PNG 附件，请逐张核图后再定模型。" if batch["n_images"] else "本批为纯文字题。"
    return f"""\
请你作为初中数学题库 V2 检索归属专家，完整阅读附件中的《CLASSIFY_GUIDE_V2.md》和《classify_input.md》（波次 `{wave_name}` 批次 `{bid}` 共 {batch['count']} 题：{qlist}），逐题独立验算标准解析并输出极简 V2 分类 JSON。

### 关键要求
1. {img_note}
2. **只需输出极简语义字段**（`answer_html` 与 5 项哈希由本机脚本自动回填，严禁输出 `answer_html` 或多余字段）：
   - `qid`（整数）、`status`（`"usable"` 或 `"needs_review"`）、`reasons`（`usable` 必须 `[]`；`needs_review` 写具体中文理由数组）、`domain`（`"algebra"` 或 `"geometry"`）、`curriculum_nodes`（严格使用 `CLASSIFY_GUIDE_V2.md` 第 3.5 节精确节点码数组）、`parts`（每问含 `scope`, `goal`, `model_id`, `secondary_models`, `solution_summary`, `anchors`, `taxonomy_intents`）。
3. **源题与解析质量核查**：重点核对附件中标注的“预检提示”，同时逐题独立排查是否还有非习题知识卡、题型误标（无选项选择题/无空位填空题/单空解答题）、OCR错印、数学无解/漏分类讨论或解析硬错；凡存在硬伤一律标 `status: "needs_review"` 并写明理由。
4. **严格枚举**：`model_id` 必须与 `domain` 一致；`secondary_models` 0–2 个且不同于 `model_id`；`solution_summary` 15–80 字忠实当前题面与解法（严禁串题）；概念/性质默写题用 `definition`/`recall_properties`，应用题按实际目标标注；`scope` 严防把图号或选项编号拆成伪分问。

### 严格输出格式
仅在单个 ` ```json ` 代码块内输出合法 UTF-8 JSON，按原顺序包含全部 {batch['count']} 题：
```json
{{
  "batch_id": "{bid}",
  "classifications": [
    {{
      "qid": {batch['qids'][0]},
      "status": "usable",
      "reasons": [],
      "domain": "algebra",
      "curriculum_nodes": ["pep:8b:19.1"],
      "parts": [
        {{
          "scope": "整题",
          "goal": "calculate",
          "model_id": "radical_operations",
          "secondary_models": [],
          "solution_summary": "一句具体中文解法摘要（15-80字）。",
          "anchors": [],
          "taxonomy_intents": []
        }}
      ]
    }}
  ]
}}
```
"""


def hydrate_batch(batch: dict, parsed: dict, item_by_qid: dict[int, dict], valid_nodes: set[str], valid_models: dict[str, str]) -> list[dict]:
    rows = parsed.get("classifications") or parsed.get("entries") or []
    by_qid = {int(r["qid"]): r for r in rows}
    expected = set(batch["qids"])
    if len(by_qid) != len(rows) or set(by_qid) != expected:
        raise ValueError(f"{batch['batch_id']} qid mismatch: missing={sorted(expected - set(by_qid))} extra={sorted(set(by_qid) - expected)}")

    hydrated = []
    for qid in batch["qids"]:
        r = by_qid[qid]
        it = item_by_qid[qid]
        status = r["status"]
        if status not in ("usable", "needs_review"):
            raise ValueError(f"Q{qid} invalid status {status}")
        reasons = list(r.get("reasons") or [])
        if status == "usable":
            reasons = []
        elif not reasons:
            raise ValueError(f"Q{qid} needs_review missing reasons")
        domain = r["domain"]
        if domain not in ("algebra", "geometry"):
            raise ValueError(f"Q{qid} invalid domain {domain}")
        cnodes = [n for n in (r.get("curriculum_nodes") or []) if n in valid_nodes]
        if not cnodes:
            raise ValueError(f"Q{qid} invalid/empty curriculum_nodes: {r.get('curriculum_nodes')}")

        parts = []
        for p in r.get("parts") or []:
            sc = str(p["scope"]).strip()
            m = re.fullmatch(r"(?:第)?[（(](\d+)[）)](?:问)?(·[①②③④⑤⑥⑦⑧⑨⑩])?", sc)
            if m:
                sc = f"第（{m[1]}）问" + (m[2] or "")
            mid = p["model_id"]
            if mid not in valid_models:
                raise ValueError(f"Q{qid} unknown model_id {mid}")
            if valid_models[mid] not in (domain, "mixed"):
                raise ValueError(f"Q{qid} model {mid} ({valid_models[mid]}) mismatches domain {domain}")
            goal = p["goal"]
            if goal not in VALID_GOALS and not (status == "needs_review" and goal == "unknown"):
                raise ValueError(f"Q{qid} invalid goal {goal}")
            sec = []
            for sm in p.get("secondary_models") or []:
                if sm in valid_models and sm != mid and sm != "composite_unassigned" and sm not in sec:
                    sec.append(sm)
                if len(sec) >= 2:
                    break
            intents = [x for x in (p.get("taxonomy_intents") or []) if x in VALID_INTENTS]
            summary = (p.get("solution_summary") or "").strip()[:395]
            if not summary:
                raise ValueError(f"Q{qid} empty solution_summary")
            parts.append({
                "scope": sc,
                "goal": goal,
                "model_id": mid,
                "secondary_models": sec,
                "solution_summary": summary,
                "anchors": list(p.get("anchors") or []),
                "taxonomy_intents": intents,
            })
        if not parts:
            raise ValueError(f"Q{qid} empty parts")

        origin = it.get("origin") or it.get("origin_hint") or "no_reference_solve"
        verification = it.get("verification") or "self_checked"
        binding_mode = it.get("binding_mode") or "content"
        profile_revision = int(it.get("profile_revision") or 1)
        if verification == "conflict":
            status = "needs_review"
            if not reasons:
                reasons = ["解析结论与参考答案存在冲突，待教师复核"]
        elif verification == "uncertain":
            status = "abstained"
            if not reasons:
                reasons = ["题干条件或图形信息不足以唯一求解"]

        hydrated.append({
            "source_key": it["source_key"],
            **{k: it[k] for k in BINDINGS},
            "binding_mode": binding_mode,
            "profile_revision": profile_revision,
            "semantic_version": 2,
            "quality_version": 1,
            "status": status,
            "domain": domain,
            "curriculum_nodes": cnodes,
            "parts": parts,
            "reasons": reasons,
            "solution_draft": {
                "html": it["answer_html"],
                "origin": origin,
                "verification": verification,
            },
            "provenance": it.get("provenance") or "全库 V2 网页端 Gemini Neon 离线极简归属+本机脚本确定性回填与原生校验；非教师审核。",
        })
    return hydrated


def validate_hydrated(entries: list[dict], tmp_path: Path) -> dict:
    write(tmp_path, payload(entries))
    try:
        return native("validate", RO, "--sidecar", tmp_path)
    finally:
        tmp_path.unlink(missing_ok=True)


async def run_batches(w: Path, manifest: list[dict], item_by_qid: dict[int, dict], args) -> int:
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client

    valid_nodes, valid_models = load_vocab()
    broot = w / "classify/neon_batches"
    only = {x for a in (args.batches or []) for x in a.split(",")} or None
    todo = []
    for b in manifest:
        if only and b["batch_id"] not in only:
            continue
        out_p = broot / b["batch_id"] / "output.json"
        if not args.force and out_p.exists():
            print(f"[SKIP] {b['batch_id']} already completed", flush=True)
            continue
        todo.append(b)
    if not todo:
        return 0

    env = dict(os.environ)
    env["GEMINI_MCP_PROXY"] = "http://127.0.0.1:7890"
    env["GEMINI_MCP_WORKERS"] = "1"
    env["GEMINI_MCP_MIN_INTERVAL"] = "9.0"
    env["PYTHONUTF8"] = "1"
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    params = StdioServerParameters(
        command=str(MCP_PYTHON),
        args=["-m", "gemini_web_mcp", "serve"],
        cwd=r"D:\agent\mcp\gemini-web-mcp",
        env=env,
    )

    failed = 0
    t_all = time.monotonic()
    async with stdio_client(params) as (reader, writer):
        async with ClientSession(reader, writer) as session:
            await session.initialize()
            m_data = parse_tool_json(await session.call_tool("gemini_list_task_models", {"refresh": False}))
            if blocked(m_data):
                return 10
            if not m_data.get("usable"):
                print("ABORT: Gemini account not usable:", m_data, flush=True)
                return 3

            for idx, b in enumerate(todo, 1):
                bid = b["batch_id"]
                bdir = broot / bid
                prompt = build_prompt(b, w.name)
                print(f"\n[{idx}/{len(todo)}] START {bid} | q={b['count']} imgs={b['n_images']}", flush=True)
                ok = False
                for attempt in range(1, 3):
                    pending = bdir / "pending_task.json"
                    if pending.exists():
                        data = read(pending)
                    else:
                        res = await session.call_tool(
                            "gemini_run_task",
                            {"prompt": prompt, "model": args.model, "files": b["upload_files"], "wait_seconds": 90},
                        )
                        data = parse_tool_json(res)
                        if data.get("task_id") and data.get("status") in ("queued", "running"):
                            write(pending, data)
                    tid = data.get("task_id")
                    while not blocked(data) and data.get("status") in ("queued", "running"):
                        poll = await session.call_tool("gemini_task_result", {"task_id": tid, "wait_seconds": 90})
                        data = parse_tool_json(poll)
                    write(bdir / f"raw_attempt_{attempt}.json", data)
                    pending.unlink(missing_ok=True)
                    if blocked(data):
                        print(f"HARD STOP: blocked=true on {bid}", flush=True)
                        return 10
                    if data.get("status") != "succeeded":
                        print(f"  [{bid} a{attempt}] status={data.get('status')}", flush=True)
                        continue
                    try:
                        parsed = extract_json_payload(data.get("text") or "")
                        hydrated = hydrate_batch(b, parsed, item_by_qid, valid_nodes, valid_models)
                        val = validate_hydrated(hydrated, bdir / "_tmp_validate.json")
                    except Exception as exc:
                        print(f"  [{bid} a{attempt}] validation error: {exc}", flush=True)
                        write(bdir / f"invalid_attempt_{attempt}.json", {"error": str(exc), "raw_text": data.get("text")})
                        continue
                    write(bdir / "output.json", {"batch_id": bid, "entries": hydrated, "native_validate": val, "task_id": tid})
                    print(f"  [{bid}] DONE entries={len(hydrated)} warnings={val.get('style_warning_counts')}", flush=True)
                    ok = True
                    break
                if not ok:
                    failed += 1
    print(f"\nClassify batches finished in {(time.monotonic()-t_all)/60:.1f} min: failed={failed}", flush=True)
    return 0 if failed == 0 else 2


def scatter_to_shards(w: Path, manifest: list[dict]) -> None:
    broot = w / "classify/neon_batches"
    by_key: dict[str, dict] = {}
    for b in manifest:
        out_p = broot / b["batch_id"] / "output.json"
        if not out_p.exists():
            raise FileNotFoundError(f"Missing completed batch {out_p}")
        for ent in read(out_p)["entries"]:
            by_key[ent["source_key"]] = ent

    (w / "classify/outputs").mkdir(parents=True, exist_ok=True)
    for sf in read(w / "classify/shards_index.json"):
        shard = read(w / "classify/shards" / sf)
        entries = [by_key[it["source_key"]] for it in shard["items"]]
        out_p = w / "classify/outputs" / sf
        write(out_p, payload(entries))
        rep = native("validate", RO, "--sidecar", out_p)
        usable = sum(1 for e in entries if e["status"] == "usable")
        nr = len(entries) - usable
        print(f"  [SCATTER] {sf}: entries={len(entries)} usable={usable} nr={nr} valid={rep['valid']} warns={rep.get('style_warning_counts')}", flush=True)


def main() -> None:
    ap = cli()
    ap.add_argument("--model", default="gemini-neon-task")
    ap.add_argument("--text-limit", type=int, default=25)
    ap.add_argument("--batches", nargs="+")
    ap.add_argument("--force", action="store_true")
    ap.add_argument("--pack-only", action="store_true")
    args = ap.parse_args()

    if not args.pack_only and importlib.util.find_spec("mcp") is None:
        if Path(sys.executable).resolve() == MCP_PYTHON.resolve():
            raise RuntimeError("mcp dependency unavailable")
        sys.exit(subprocess.call([MCP_PYTHON, "-B", "-X", "utf8", __file__, *sys.argv[1:]]))

    w = wave(args.wave)
    shard_files = read(w / "classify/shards_index.json")
    item_by_qid = {
        int(it["qid"]): it
        for sf in shard_files
        for it in read(w / "classify/shards" / sf)["items"]
    }
    manifest = pack_classify_batches(w, text_limit=args.text_limit)
    print(f"Packed {w.name} classify into {len(manifest)} Web Gemini batches ({sum(b['count'] for b in manifest)} Qs).", flush=True)
    if args.pack_only:
        return

    with lock(GEMINI_LOCK):
        rc = asyncio.run(run_batches(w, manifest, item_by_qid, args))
    if rc == 0:
        scatter_to_shards(w, manifest)
    sys.exit(rc)


if __name__ == "__main__":
    main()
