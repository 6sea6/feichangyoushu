"""Step 5a: Web Gemini (gemini-neon-task) edge judging with deterministic optimization:
1. Reuse already-finalized reverse edges from merged/v2_merged_edges.json when symmetric.
2. Deduplicate mutual (A->B, B->A) pairs within the wave -> judge once, auto-mirror!
3. Pack dense slim batches (50 text pairs/batch or <=7 PNGs/batch) for gemini-web-mcp.
4. Deterministically hydrate hashes, enforce concept firewall & lint checks, validate via
   feichang-math.exe edges-validate, and scatter to standard waves/<w>/edges/outputs/edge_shard_*.json.
"""
from __future__ import annotations

import asyncio
import importlib.util
import os
import re
import subprocess
import sys
import time
from collections import Counter
from pathlib import Path
from PIL import Image

from common import *
from lint_edges import is_8a_only, has_8b_theorem_node, lint_entries, valid_scopes
from math_text import html_to_readable

MCP_PYTHON = Path(r"D:\agent\mcp\gemini-web-mcp\.venv\Scripts\python.exe")
SVG_BLOCK_RE = re.compile(r"<svg\b[^>]*>.*?</svg\s*>", re.I | re.S)
VALID_TIERS = {"equivalent", "variant", "related", "reject"}
BLOCKED_MESSAGE = re.compile(r"\b(?:blocked|auth_failed)\b", re.I)
UNSAFE_PAIR_LABEL = re.compile(r"[ABＡＢ甲乙]\s*题", re.I)
DIRECTIONAL_REASON = re.compile(r"本题|候选题|源题|目标题|前者|后者")
DIFF_SIDES = re.compile(r"\s*(?:本题|源题)[：:]\s*(.+?)[；;]\s*候选题[：:]\s*(.+?)\s*", re.S)
DIFF_LABEL = re.compile(r"(?:本题|源题|候选题)[：:]")
HARD_WARNING_CODES = {
    "cross_grade_8a_to_8b_default",
    "ch16_ch17_reverse_default",
    "asymmetric_multipart_whole_default",
}


def is_blocked(resp) -> bool:
    if isinstance(resp, str):
        return bool(BLOCKED_MESSAGE.search(resp))
    if not isinstance(resp, dict):
        return False
    if resp.get("blocked") is True or any(
        is_blocked(resp.get(key)) for key in ("status", "type", "message", "code", "kind")
    ):
        return True
    error = resp.get("error")
    return is_blocked(error)


def parse_tool_json(res) -> dict:
    for block in res.content:
        if getattr(block, "type", None) == "text":
            try:
                data = json.loads(block.text)
            except json.JSONDecodeError:
                data = block.text
            return data if isinstance(data, dict) else {"error": data}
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


def swap_diff_zh(diff_zh: str) -> str | None:
    sides = DIFF_SIDES.fullmatch(diff_zh)
    if not sides:
        return None
    source, target = (x.strip() for x in sides.groups())
    if not source or not target or DIFF_LABEL.search(source) or DIFF_LABEL.search(target):
        return None
    return f"本题：{target}；候选题：{source}"


def symmetric_for_prior_reuse(sp: dict, tp: dict, tier: str) -> bool:
    # Avoid blind mirroring across 8a <-> 8b on variant/related because prerequisite asymmetry matters.
    if tier in ("variant", "related"):
        if (is_8a_only(sp) and has_8b_theorem_node(tp)) or (is_8a_only(tp) and has_8b_theorem_node(sp)):
            return False
    return True


def validate_batch_ids(requested: set[str], planned: set[str]) -> None:
    unknown = requested - planned
    if unknown:
        raise ValueError(f"Unknown --batches IDs: {', '.join(sorted(unknown))}")


def build_edge_plan(
    w: Path, text_pair_limit: int = 50, img_limit: int = 7, *, requested_batches: set[str] | None = None
) -> tuple[dict, list[dict]]:
    if text_pair_limit <= 0:
        raise ValueError("--pair-limit must be greater than zero")
    cand = read(w / "candidates.json")
    docs_by_id = {int(d["id"]): d for d in cand["documents"]}
    docs_by_key = {d["source_key"]: d for d in cand["documents"]}
    sc_path = w / "pending_sidecar.json"
    profiles = {e["source_key"]: e for e in read(sc_path)["entries"]}

    # Build expected directed pair set from shards
    expected_directed: dict[tuple[str, str], tuple[int, int]] = {}
    for sf in read(w / "edges/shards_index.json"):
        pkt = read(w / "edges/shards" / sf)
        dmap = pkt["documents"]
        for s in pkt["sources"]:
            sid = int(s["id"])
            sk = dmap[str(sid)]["source_key"]
            for c in s["candidates"]:
                cid = int(c["id"])
                tk = dmap[str(cid)]["source_key"]
                expected_directed[(sk, tk)] = (sid, cid)

    # Index finalized prior edges (excluding current wave)
    wave_sources = {sk for sk, _ in expected_directed}
    prior_raw = read(MERGED / "v2_merged_edges.json")["entries"]
    prior_by_pair: dict[tuple[str, str], list[dict]] = {}
    for pe in prior_raw:
        if pe["source_key"] not in wave_sources:
            prior_by_pair.setdefault((pe["source_key"], pe["target_key"]), []).append(pe)

    reused_edges: list[dict] = []
    reused_pairs: set[tuple[str, str]] = set()
    for (sk, tk) in sorted(expected_directed):
        rev_list = prior_by_pair.get((tk, sk))
        if rev_list and len(rev_list) == 1:
            rev = rev_list[0]
            sp, tp = profiles[sk], profiles[tk]
            diff = swap_diff_zh(rev.get("diff_zh") or "")
            reason = rev.get("reason_zh") or ""
            if (diff is not None and reason.strip() and not DIRECTIONAL_REASON.search(reason)
                    and not UNSAFE_PAIR_LABEL.search(reason) and symmetric_for_prior_reuse(sp, tp, rev["tier"])):
                mirror = {
                    "source_key": sk,
                    "source_scope": rev["target_scope"],
                    "target_key": tk,
                    "target_scope": rev["source_scope"],
                    "tier": rev["tier"],
                    "reason_zh": reason,
                    "diff_zh": diff,
                    "source_digest": docs_by_key[sk]["content_digest"],
                    "source_asset_hashes": docs_by_key[sk]["asset_hashes"],
                    "target_digest": docs_by_key[tk]["content_digest"],
                    "target_asset_hashes": docs_by_key[tk]["asset_hashes"],
                    "judged_at": "2026-12-08",
                    "provenance": "全库 V2 确定性逆边镜像复用（源自既有审定库同级对称边，脚本校验通过）；top12",
                }
                prior_lint = lint_entries([rev], profiles)
                mirror_lint = lint_entries([mirror], profiles)
                if any(report["error_count"] or HARD_WARNING_CODES.intersection(report["warning_types"])
                       for report in (prior_lint, mirror_lint)):
                    continue
                reused_edges.append(mirror)
                reused_pairs.add((sk, tk))

    # Deduplicate remaining mutual pairs within current wave
    tasks: list[dict] = []
    covered: set[tuple[str, str]] = set(reused_pairs)
    for (sk, tk), (sid, cid) in sorted(expected_directed.items(), key=lambda kv: kv[1]):
        if (sk, tk) in covered:
            continue
        is_mutual = (tk, sk) in expected_directed and (tk, sk) not in covered
        a_imgs = list(docs_by_id[sid].get("asset_hashes") or {})
        b_imgs = list(docs_by_id[cid].get("asset_hashes") or {})
        tasks.append({
            "a_id": sid,
            "b_id": cid,
            "a_key": sk,
            "b_key": tk,
            "bidirectional": is_mutual,
            "has_img": bool(a_imgs or b_imgs),
            "img_keys": sorted(set(a_imgs + b_imgs)),
        })
        covered.add((sk, tk))
        if is_mutual:
            covered.add((tk, sk))
    assert covered == set(expected_directed)

    text_tasks = [t for t in tasks if not t["has_img"]]
    img_tasks = [t for t in tasks if t["has_img"]]

    groups: list[tuple[str, list[dict]]] = []
    for i in range(0, len(text_tasks), text_pair_limit):
        groups.append(("text", text_tasks[i : i + text_pair_limit]))

    cur: list[dict] = []
    cur_imgs: set[str] = set()
    for t in img_tasks:
        cand_imgs = cur_imgs | set(t["img_keys"])
        if cur and (len(cand_imgs) > img_limit or len(cur) >= 24):
            groups.append(("img", cur))
            cur, cur_imgs = [], set()
        cur.append(t)
        cur_imgs |= set(t["img_keys"])
    if cur:
        groups.append(("img", cur))

    planned = {
        f"eb{idx:03d}_{kind}": [{**t, "pair_id": f"P{pidx:03d}"} for pidx, t in enumerate(grp, 1)]
        for idx, (kind, grp) in enumerate(groups, 1)
    }
    validate_batch_ids(requested_batches or set(), set(planned))
    broot = w / "edges/neon_batches"
    old_manifest = broot / "manifest.json"
    if old_manifest.is_file():
        # A tighter prior-reuse policy can move pairs between numbered batches.
        # Never attach a saved response or pending task to a different pair list.
        for old in read(old_manifest):
            bid = old["batch_id"]
            if bid in planned and old["pairs"] != planned[bid] and any(
                (broot / bid / name).is_file() for name in ("output.json", "pending_task.json")
            ):
                raise ValueError(f"{bid} saved state belongs to a different pair list; archive it before repacking")
    broot.mkdir(parents=True, exist_ok=True)
    write(broot / "reused_prior_edges.json", reused_edges)

    manifest = []
    for idx, (kind, grp) in enumerate(groups, 1):
        bid = f"eb{idx:03d}_{kind}"
        bdir = broot / bid
        bdir.mkdir(parents=True, exist_ok=True)
        files = [PIPE / "EDGE_GUIDE_V2.md"]

        # Unique docs in batch
        doc_ids = sorted({t["a_id"] for t in grp} | {t["b_id"] for t in grp})
        asset_to_png: dict[str, str] = {}
        img_counter = 0
        for did in doc_ids:
            d = docs_by_id[did]
            for ak in sorted(d.get("asset_hashes") or {}):
                if ak in asset_to_png:
                    continue
                img_counter += 1
                src = WS / "assets" / Path(ak).name
                out = bdir / f"IMG_{img_counter:02d}_Q{did}.png"
                if src.suffix.lower() == ".svg":
                    png_src = WORK / "svg_png" / (src.stem + ".png")
                    if not png_src.is_file():
                        render([src], WORK / "svg_png")
                    out.write_bytes(png_src.read_bytes())
                else:
                    with Image.open(src) as im:
                        im.save(out, "PNG")
                files.append(out)
                asset_to_png[ak] = out.name

        lines = [f"# {w.name} Top-12 有向边精判批次 {bid}（共 {len(grp)} 组题对）", "## 一、涉及题目卡片（每题仅列一次）"]
        for did in doc_ids:
            d = docs_by_id[did]
            prof = profiles[d["source_key"]]
            p_desc = "；".join(
                f"{p['scope']}[{p['goal']}|{p['model_id']}{'+'+','.join(p['secondary_models']) if p.get('secondary_models') else ''}]:{p['solution_summary']}"
                for p in prof["parts"]
            )
            stem = "\n".join(html_to_readable(pg["html"]) for pg in d["pages"])
            ans = html_to_readable(d["solution_draft"]["html"])
            if len(ans) > 520:
                ans = ans[:520] + "…"
            imgs = [asset_to_png[ak] for ak in sorted(d.get("asset_hashes") or {}) if ak in asset_to_png]
            lines.append(
                f"### Q{did} | {d['source_key']} | {prof['domain']} | 节点:{','.join(prof['curriculum_nodes'])} | 附图:{','.join(imgs) or '无'}\n"
                f"- 分类与合法分问：{p_desc}\n"
                f"- 题干：{stem}\n"
                f"- 解答要点：{ans}"
            )

        lines.append("## 二、待判题对清单（逐对精判，严禁遗漏）")
        pair_records = planned[bid]
        for t in pair_records:
            pid = t["pair_id"]
            mode = "双向(A↔B)" if t["bidirectional"] else "单向(A→B)"
            lines.append(f"- `{pid}`: Q{t['a_id']} → Q{t['b_id']} [{mode}]")

        md_path = bdir / "pairs.md"
        md_path.write_text("\n\n".join(lines), encoding="utf8")
        files.append(md_path)
        assert len(files) <= 10, f"{bid} has {len(files)} upload files (>10)"
        manifest.append({
            "batch_id": bid,
            "kind": kind,
            "pair_count": len(pair_records),
            "directed_count": sum(2 if p["bidirectional"] else 1 for p in pair_records),
            "n_images": len(files) - 2,
            "upload_files": [str(f) for f in files],
            "pairs": pair_records,
        })

    plan_summary = {
        "wave": w.name,
        "total_directed_expected": len(expected_directed),
        "reused_from_prior": len(reused_edges),
        "unique_pairs_to_judge": len(tasks),
        "mutual_pairs_deduped": sum(1 for t in tasks if t["bidirectional"]),
        "batches": len(manifest),
        "text_batches": sum(1 for b in manifest if b["kind"] == "text"),
        "img_batches": sum(1 for b in manifest if b["kind"] == "img"),
    }
    write(broot / "manifest.json", manifest)
    write(broot / "plan_summary.json", plan_summary)
    return plan_summary, manifest


def build_prompt(batch: dict, wave_name: str) -> str:
    bid = batch["batch_id"]
    img_note = "本批附有原题图 PNG，请务必核图判断。" if batch["n_images"] else "本批全部为纯文字代数题对。"
    return f"""\
请你作为初中数学教研与检索精判专家，完整阅读附件中的《EDGE_GUIDE_V2.md》和《pairs.md》（波次 `{wave_name}` 批次 `{bid}` 共 {batch['pair_count']} 组题对），逐对精准判定四档关系与分问作用域，并输出极简 JSON。

### 硬性红线（本机脚本将自动校验，任何违例将触发退回）
1. {img_note}
2. **概念题防火墙（绝对 0 违例）**：凡任一侧所选分问的 `goal` 为 `definition` 或 `recall_properties`（概念/性质默写），另一侧为实作计算/求解/证明时，`tier` **最高只能为 `"related"`**，严禁给 `"equivalent"` 或 `"variant"`！
3. **跨学段与正逆方向红线**：
   - 八上（`pep:8a:*`）源题指向依赖八下定理（`pep:8b:19/20/21.*` 二次根式/勾股/四边形）的目标题，最高 `"related"`；
   - 正向“整式乘法/公式展开”（16章）与逆向“因式分解”（17章）互为逆运算，最高 `"related"`；
   - 纯分式化简求值与解分式方程任务目标不同，须区分粒度；
   - 同章姊妹模型或基础→进阶延伸保留 `"related"`，仅主题/方法明显无关的噪音候选定 `"reject"`。
4. **粒度守恒**：多问综合题与单问小题在默认档（`equivalent`/`variant`）下，必须把多问侧精确绑定到匹配分问（如 `"第（1）问"`），严禁粗绑 `"整题"`！`a_scope` / `b_scope` 必须严格取自该题合法分问或 `"整题"`。
5. **双向题对**：标 `[双向(A↔B)]` 的题对只需输出 1 条记录，脚本自动镜像生成反向边；若正反两向因前置基础/跨学段确实档位不同，可额外填 `"reverse_tier"`，否则填 `null`。
6. **文案硬规范**：
   - `reason_zh` 严格 **20–75 字**，忠实描述所绑分问的真实算式/方法（严禁写“A题/B题”等顺序代词以确保双向镜像自然通用，也严禁出现与某侧事实不符的“均用到…”泛化模板！）；
   - `diff_a` 写 A 题具体特点（8–35 字），`diff_b` 写 B 题具体特点（8–35 字），脚本自动拼装为 `本题：...；候选题：...` 并双向对调！

### 严格输出格式
仅在单个 ` ```json ` 代码块内输出合法 UTF-8 JSON，覆盖全部 {batch['pair_count']} 组 `pair_id`（`P001`..`P{batch['pair_count']:03d}`）：
```json
{{
  "batch_id": "{bid}",
  "judgments": [
    {{
      "pair_id": "P001",
      "a_scope": "整题",
      "b_scope": "整题",
      "tier": "variant",
      "reverse_tier": null,
      "reason_zh": "共同解法：两题均先分解分母求最简公分母，再通分合并分子并约分至最简分式。",
      "diff_a": "两项异分母分式减法并代入定值求值",
      "diff_b": "三项分式混合加减且须先提公因式分解分母"
    }}
  ]
}}
```
"""


def normalize_scope(sc: str, prof: dict) -> str:
    sc = str(sc or "整题").strip()
    m = re.fullmatch(r"(?:第)?[（(](\d+)[）)](?:问)?(·[①②③④⑤⑥⑦⑧⑨⑩])?", sc)
    if m:
        sc = f"第（{m[1]}）问" + (m[2] or "")
    allowed = valid_scopes(prof)
    if sc in allowed:
        return sc
    if len(prof["parts"]) == 1:
        return prof["parts"][0]["scope"]
    raise ValueError(f"{prof['source_key']} invalid scope {sc!r}, allowed={sorted(allowed)}")


def hydrate_edge_batch(batch: dict, parsed: dict, docs_by_key: dict[str, dict], profiles: dict[str, dict]) -> list[dict]:
    rows = parsed.get("judgments") or parsed.get("entries") or []
    by_pid = {str(r["pair_id"]).strip(): r for r in rows}
    expected = {p["pair_id"] for p in batch["pairs"]}
    if len(by_pid) != len(rows) or set(by_pid) != expected:
        raise ValueError(f"{batch['batch_id']} pair_id mismatch: missing={sorted(expected - set(by_pid))} extra={sorted(set(by_pid) - expected)}")

    entries = []
    for p in batch["pairs"]:
        r = by_pid[p["pair_id"]]
        ak, bk = p["a_key"], p["b_key"]
        ap, bp = profiles[ak], profiles[bk]
        a_scope = normalize_scope(r.get("a_scope", "整题"), ap)
        b_scope = normalize_scope(r.get("b_scope", "整题"), bp)
        tier = str(r["tier"]).strip()
        if tier not in VALID_TIERS:
            raise ValueError(f"{p['pair_id']} invalid tier {tier}")
        rev_tier = str(r["reverse_tier"]).strip() if r.get("reverse_tier") else tier
        if rev_tier not in VALID_TIERS:
            raise ValueError(f"{p['pair_id']} invalid reverse_tier {rev_tier}")

        rz = str(r.get("reason_zh") or "").strip()
        if UNSAFE_PAIR_LABEL.search(rz):
            raise ValueError(f"{p['pair_id']} reason_zh contains a directional pair label")
        if len(rz) < 15:
            raise ValueError(f"{p['pair_id']} reason_zh too short ({len(rz)}): {rz}")
        if len(rz) > 80:
            rz = rz[:79].rstrip("，、；") + "。"

        da = str(r.get("diff_a") or "").strip().rstrip("。.")
        db = str(r.get("diff_b") or "").strip().rstrip("。.")
        if not da or not db:
            raise ValueError(f"{p['pair_id']} empty diff_a/diff_b")

        def make_entry(sk: str, ss: str, tk: str, ts: str, t_val: str, d1: str, d2: str) -> dict:
            return {
                "source_key": sk,
                "source_scope": ss,
                "target_key": tk,
                "target_scope": ts,
                "tier": t_val,
                "reason_zh": rz,
                "diff_zh": f"本题：{d1}；候选题：{d2}。",
                "source_digest": docs_by_key[sk]["content_digest"],
                "source_asset_hashes": docs_by_key[sk]["asset_hashes"],
                "target_digest": docs_by_key[tk]["content_digest"],
                "target_asset_hashes": docs_by_key[tk]["asset_hashes"],
                "judged_at": "2026-12-08",
                "provenance": "全库 V2 网页端 Gemini Neon 离线精判+本机脚本无向去重镜像与防火墙校验；非教师审核；top12",
            }

        entries.append(make_entry(ak, a_scope, bk, b_scope, tier, da, db))
        if p["bidirectional"]:
            entries.append(make_entry(bk, b_scope, ak, a_scope, rev_tier, db, da))

    lint_rep = lint_entries(entries, profiles)
    if lint_rep["error_count"]:
        raise ValueError(f"{batch['batch_id']} lint errors: {lint_rep['errors'][:5]}")
    hard_warnings = [w for w in lint_rep["warnings"] if w["code"] in HARD_WARNING_CODES]
    if hard_warnings:
        raise ValueError(f"{batch['batch_id']} directional or scope violations: {hard_warnings[:5]}")
    return entries


def validate_edge_batch(entries: list[dict], tmp_path: Path) -> dict:
    write(tmp_path, payload(entries, edges=True))
    try:
        return native("edges-validate", WS, "--sidecar", tmp_path)
    finally:
        tmp_path.unlink(missing_ok=True)


async def run_batches(w: Path, manifest: list[dict], docs_by_key: dict[str, dict], profiles: dict[str, dict], args) -> int:
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client

    broot = w / "edges/neon_batches"
    only = batch_selection(args.batches)
    validate_batch_ids(only, {b["batch_id"] for b in manifest})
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
            if is_blocked(m_data):
                print("HARD STOP: Gemini task model listing blocked", flush=True)
                return 10
            if not m_data.get("usable") or not any(
                isinstance(model, dict) and model.get("name") == args.model and model.get("available") is True
                for model in m_data.get("models") or []
            ):
                print(f"ABORT: Gemini task model unavailable: {args.model}", flush=True)
                return 3

            for idx, b in enumerate(todo, 1):
                bid = b["batch_id"]
                bdir = broot / bid
                prompt = build_prompt(b, w.name)
                print(
                    f"\n[{idx}/{len(todo)}] START {bid} | pairs={b['pair_count']} (directed={b['directed_count']}) imgs={b['n_images']}",
                    flush=True,
                )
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
                        if not is_blocked(data) and data.get("task_id") and data.get("status") in ("queued", "running"):
                            write(pending, data)
                    tid = data.get("task_id")
                    while not is_blocked(data) and data.get("status") in ("queued", "running"):
                        poll = await session.call_tool("gemini_task_result", {"task_id": tid, "wait_seconds": 90})
                        data = parse_tool_json(poll)
                    write(bdir / f"raw_attempt_{attempt}.json", data)
                    pending.unlink(missing_ok=True)
                    if is_blocked(data):
                        print(f"HARD STOP: blocked=true on {bid}", flush=True)
                        return 10
                    if data.get("status") != "succeeded":
                        print(f"  [{bid} a{attempt}] status={data.get('status')}", flush=True)
                        continue
                    try:
                        parsed = extract_json_payload(data.get("text") or "")
                        entries = hydrate_edge_batch(b, parsed, docs_by_key, profiles)
                        val = validate_edge_batch(entries, bdir / "_tmp_edges_validate.json")
                    except Exception as exc:
                        print(f"  [{bid} a{attempt}] error: {exc}", flush=True)
                        write(bdir / f"invalid_attempt_{attempt}.json", {"error": str(exc), "raw_text": data.get("text")})
                        continue
                    tiers = dict(Counter(e["tier"] for e in entries))
                    write(bdir / "output.json", {"batch_id": bid, "entries": entries, "tiers": tiers, "native_validate": val, "task_id": tid})
                    print(f"  [{bid}] DONE directed={len(entries)} tiers={tiers}", flush=True)
                    ok = True
                    break
                if not ok:
                    failed += 1
    print(f"\nEdge batches finished in {(time.monotonic()-t_all)/60:.1f} min: failed={failed}", flush=True)
    return 0 if failed == 0 else 2


def scatter_to_edge_shards(w: Path, manifest: list[dict], profiles: dict[str, dict]) -> None:
    broot = w / "edges/neon_batches"
    by_pair: dict[tuple[str, str], dict] = {}
    for e in read(broot / "reused_prior_edges.json"):
        by_pair[(e["source_key"], e["target_key"])] = e
    for b in manifest:
        out_p = broot / b["batch_id"] / "output.json"
        if not out_p.exists():
            raise FileNotFoundError(f"Missing completed edge batch {out_p}")
        for e in read(out_p)["entries"]:
            by_pair[(e["source_key"], e["target_key"])] = e

    (w / "edges/outputs").mkdir(parents=True, exist_ok=True)
    all_entries = []
    for sf in read(w / "edges/shards_index.json"):
        pkt = read(w / "edges/shards" / sf)
        dmap = pkt["documents"]
        entries = []
        for s in pkt["sources"]:
            sk = dmap[str(s["id"])]["source_key"]
            for c in s["candidates"]:
                tk = dmap[str(c["id"])]["source_key"]
                entries.append(by_pair[(sk, tk)])
        out_p = w / "edges/outputs" / sf
        write(out_p, payload(entries, edges=True))
        rep = native("edges-validate", WS, "--sidecar", out_p)
        tiers = dict(Counter(e["tier"] for e in entries))
        print(f"  [SCATTER] {sf}: entries={len(entries)} valid={rep['valid']} tiers={tiers}", flush=True)
        all_entries.extend(entries)

    lrep = lint_entries(all_entries, profiles)
    write(w / "edges/neon_lint_report.json", lrep)
    print(
        f"  [LINT] total={lrep['entries']} errors={lrep['error_count']} warnings={lrep['warning_count']} {lrep['warning_types']}",
        flush=True,
    )
    assert lrep["error_count"] == 0, f"Hard lint errors remain: {lrep['errors'][:5]}"


def batch_selection(values: list[str] | None) -> set[str]:
    return {part.strip() for value in values or [] for part in value.split(",") if part.strip()}


def main() -> None:
    ap = cli()
    ap.add_argument("--model", default="gemini-neon-task")
    ap.add_argument("--pair-limit", type=int, default=50)
    ap.add_argument("--batches", nargs="+")
    ap.add_argument("--force", action="store_true")
    ap.add_argument("--pack-only", action="store_true")
    args = ap.parse_args()
    if args.pair_limit <= 0:
        ap.error("--pair-limit must be greater than zero")

    if not args.pack_only and importlib.util.find_spec("mcp") is None:
        if Path(sys.executable).resolve() == MCP_PYTHON.resolve():
            raise RuntimeError("mcp dependency unavailable")
        sys.exit(subprocess.call([MCP_PYTHON, "-B", "-X", "utf8", __file__, *sys.argv[1:]]))

    w = wave(args.wave)
    cand = read(w / "candidates.json")
    docs_by_key = {d["source_key"]: d for d in cand["documents"]}
    profiles = {e["source_key"]: e for e in read(w / "pending_sidecar.json")["entries"]}

    try:
        summary, manifest = build_edge_plan(
            w, text_pair_limit=args.pair_limit, requested_batches=batch_selection(args.batches)
        )
    except ValueError as exc:
        ap.error(str(exc))
    print("Edge plan:", json.dumps(summary, ensure_ascii=False), flush=True)
    if args.pack_only:
        return

    with lock(GEMINI_LOCK):
        rc = asyncio.run(run_batches(w, manifest, docs_by_key, profiles, args))
    if rc == 0:
        scatter_to_edge_shards(w, manifest, profiles)
    sys.exit(rc)


if __name__ == "__main__":
    main()
