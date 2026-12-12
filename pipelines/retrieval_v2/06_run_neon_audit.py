"""S6 mechanical preflight and independent Carbon answer/classification/edge audit."""
from __future__ import annotations

import asyncio
import hashlib
import importlib.util
import json
import os
import random
import re
import subprocess
import sys
import unicodedata
from collections import Counter
from pathlib import Path

from PIL import Image

from common import BINDINGS, GEMINI_LOCK, PROJECT, RO, WORK, cli, digest, exported, lock, read, render, wave, write
from lint_edges import lint_entries, valid_scopes
from math_text import html_to_readable
from scopes import native_original_scopes

MCP_PYTHON = Path(r"D:\agent\mcp\gemini-web-mcp\.venv\Scripts\python.exe")
MODEL = "gemini-carbon-task"
PROMPT_VERSION = "carbon-blind-v1"
SAMPLE_FILES = ("sample_answers_tikz.json", "sample_classify_edges.json")
BAD_ANSWER = re.compile(r"<svg\b|<!--\s*TIKZ\s*:", re.I)
ANSWER_KEY = re.compile(r"""<div\b[^>]*\bclass\s*=\s*["'][^"']*\banswer-key\b[^"']*["'][^>]*>(.*?)</div\s*>""", re.I | re.S)
TIERS = ("reject", "related", "variant", "equivalent")
DEFAULT_TIERS = {"variant", "equivalent"}
BLOCKED_MESSAGE = re.compile(r"\b(?:blocked|auth_failed)\b", re.I)


def is_blocked(data) -> bool:
    if isinstance(data, str):
        return bool(BLOCKED_MESSAGE.search(data))
    if not isinstance(data, dict):
        return False
    if data.get("blocked") is True or data.get("status") == "blocked":
        return True
    error = data.get("error")
    if isinstance(error, dict):
        if error.get("blocked") is True or is_blocked(error.get("type")):
            return True
        error = error.get("message")
    return any(is_blocked(value) for value in (error, data.get("message")) if isinstance(value, str))


def parse_tool_json(res) -> dict:
    for block in res.content:
        if getattr(block, "type", None) == "text":
            try:
                data = json.loads(block.text)
            except json.JSONDecodeError:
                data = block.text
            return data if isinstance(data, dict) else {"error": data}
    raise RuntimeError("No text content block in MCP result")


def extract_json_payload(raw_text: str) -> dict:
    text = raw_text.strip()
    if text.startswith("JSON"):
        text = text[4:].strip()
    if text.startswith("```"):
        text = re.sub(r"^```(?:json)?\s*|\s*```$", "", text)
    return json.loads(text)


def structural_report(w: Path, rep: dict) -> None:
    headline = "通过" if rep["deterministic_ok"] else "阻断：确定性机械门禁失败"
    (w / "audit/audit_web_carbon.md").write_text(
        f"# {w.name} 审计预检\n\n**{headline}**\n\n"
        f"- 全波题目 {rep['profiles']} 道，有向边 {rep['edges']} 条。\n"
        f"- 硬缺陷分类：`{rep['error_types']}`\n"
        "- 完整错误位置见 `structural_preflight.json`。\n",
        encoding="utf-8",
    )


def deterministic_structural_audit(w: Path) -> dict:
    wave_profiles = read(w / "sidecar.json")["entries"]
    cumulative = read(w / "pending_sidecar.json")["entries"]
    profiles = {e["source_key"]: e for e in cumulative}
    edges = read(w / "edges.json")["entries"]
    sources = {e["source_key"]: e for e in exported().values()}
    expected = [
        q["source_key"] for b in read(w / "batches/manifest.json")
        for q in b["questions"]
    ]
    errors = []
    actual = [e["source_key"] for e in wave_profiles]
    if Counter(actual) != Counter(expected) or len(actual) != len(set(actual)) or not actual:
        errors.append({"code": "wave_profile_coverage"})
    if len(profiles) != len(cumulative):
        errors.append({"code": "duplicate_cumulative_profile"})
    checked_assets = {}
    for prof in wave_profiles:
        key = prof["source_key"]
        source = sources.get(key, {})
        mismatch = [k for k in ("source_key", *BINDINGS) if k not in source or prof.get(k) != source[k]]
        if mismatch:
            errors.append({"code": "profile_binding", "source_key": key, "fields": mismatch})
        if profiles.get(key) != prof:
            errors.append({"code": "cumulative_profile_mismatch", "source_key": key})
        for name, sha in source.get("asset_hashes", {}).items():
            path = RO / "assets" / Path(name).name
            if path not in checked_assets:
                checked_assets[path] = digest(path) if path.is_file() else None
            if checked_assets[path] != sha:
                errors.append({"code": "source_asset_binding", "source_key": key, "asset": name})
        html = (prof.get("solution_draft") or {}).get("html") or ""
        if BAD_ANSWER.search(html) or not (html_to_readable(html).strip() or re.search(r"<img\b", html, re.I)):
            errors.append({"code": "invalid_answer_html", "source_key": key})

    for edge in edges:
        for end in ("source", "target"):
            key = edge[f"{end}_key"]
            authority = sources.get(key) or profiles.get(key, {})
            if (not authority or authority.get("content_digest") != edge.get(f"{end}_digest")
                    or authority.get("asset_hashes") != edge.get(f"{end}_asset_hashes")):
                errors.append({"code": "edge_binding", "source_key": edge["source_key"],
                               "target_key": edge["target_key"], "endpoint": end})
    try:
        lint = lint_entries(edges, profiles)
    except (ValueError, KeyError, TypeError) as exc:
        lint = {"error_count": 1, "errors": [{"code": "lint_exception", "detail": str(exc)}],
                "warning_types": {}}
    errors.extend(lint["errors"])
    rep = {
        "wave": w.name, "deterministic_ok": not errors, "profiles": len(wave_profiles),
        "edges": len(edges), "edge_lint_errors": lint["error_count"],
        "edge_lint_warnings": lint["warning_types"],
        "error_types": dict(Counter(e["code"] for e in errors)), "errors": errors,
    }
    write(w / "audit/structural_preflight.json", rep)
    structural_report(w, rep)
    return rep


def sample_inputs(w: Path):
    raw = [(w / "audit" / name).read_bytes() for name in SAMPLE_FILES]
    hashes = {name: hashlib.sha256(data).hexdigest() for name, data in zip(SAMPLE_FILES, raw)}
    return json.loads(raw[0]), json.loads(raw[1]), hashes


def image_paths(doc: dict) -> tuple[Path, ...]:
    paths = tuple(dict.fromkeys(Path(name) for name in doc.get("approved_images") or []))
    if "asset_hashes" in doc:
        expected = {Path(name).name for name in doc["asset_hashes"]}
        if {p.name for p in paths} != expected:
            raise ValueError(f"{doc['source_key']}: approved source images do not match the source asset list")
    return paths


def pack_groups(rows, images, limit):
    if limit < 1:
        raise ValueError("Batch size must be positive")
    group, paths = [], set()
    for row in rows:
        keys, required = images(row)
        if len(required) > 8:
            raise ValueError(f"{keys}: {len(required)} approved source images exceed the 8-image limit")
        if group and (len(group) >= limit or len(paths | required) > 8):
            yield group
            group, paths = [], set()
        group.append(row)
        paths.update(required)
    if group:
        yield group


def source_png(src: Path, out: Path) -> None:
    if not src.is_file():
        raise FileNotFoundError(f"Approved source image missing: {src}")
    if src.suffix.lower() == ".svg":
        png = WORK / "svg_png" / (src.stem + ".png")
        if not png.is_file():
            render([src], png.parent)
        if not png.is_file():
            raise FileNotFoundError(f"SVG renderer did not produce {png}")
        src = png
    with Image.open(src) as image:
        image.save(out, "PNG")


def taxonomy() -> tuple[dict, dict]:
    models = read(PROJECT / "content/retrieval.models.seed.json")["models"]
    nodes = read(PROJECT / "content/curriculum.pep-supplied-6vol.seed.json")
    return ({x["id"]: x["label_zh"] for x in models},
            {x["id"]: x["title"] for x in nodes})


def sha_json(value) -> str:
    return hashlib.sha256(json.dumps(value, ensure_ascii=False, sort_keys=True).encode("utf-8")).hexdigest()


def pack_blind_audit_batches(w: Path, ans_batch_size: int = 20, edge_batch_size: int = 32,
                             model: str = MODEL) -> dict:
    sa, sce, sample_hashes = sample_inputs(w)
    broot = w / "audit/neon_audit_batches"
    models, nodes = taxonomy()
    seed = {"wave": w.name, "model": model, "prompt_version": PROMPT_VERSION,
            "sample_sha256": sample_hashes, "taxonomy_sha256": sha_json([models, nodes])}
    plan = {**seed, "ans_batches": [], "edge_batches": [], "models": models, "nodes": nodes}

    def finish(bid, bdir, md_name, lines, assets, selection):
        md = bdir / md_name
        md.write_text("\n\n".join(lines), encoding="utf-8")
        files = [md, *assets.values()]
        if len(files) > 10:
            raise ValueError(f"{bid}: attachment limit exceeded")
        hashes = {f.name: digest(f) for f in files}
        fingerprint = sha_json({**seed, "batch_id": bid, **selection, "attachment_sha256": hashes})
        return {"batch_id": bid, **selection, "plan_fingerprint": fingerprint,
                "attachment_sha256": hashes, "upload_files": [str(f) for f in files]}

    def attach(doc, bdir, assets):
        names = []
        for src in image_paths(doc):
            if src not in assets:
                out = bdir / f"IMG_{len(assets) + 1:02d}.png"
                source_png(src, out)
                assets[src] = out
            names.append(assets[src].name)
        return ", ".join(names) or "无"

    def stem(doc):
        return "\n".join(html_to_readable(pg["html"]) for pg in doc["pages"])

    ans_items = sa["items"]
    for idx, group in enumerate(pack_groups(
        ans_items, lambda q: (q["source_key"], set(image_paths(q))), ans_batch_size
    ), 1):
        bid = f"ab{idx:02d}_{'img' if any(image_paths(q) for q in group) else 'text'}"
        bdir = broot / bid
        bdir.mkdir(parents=True, exist_ok=True)
        lines, assets, qids = [f"# 独立盲算与分类 {bid}"], {}, []
        for doc in group:
            qid = int(doc["qid"])
            qids.append(qid)
            lines.append(f"## Q{qid} | {doc['question_type']} | {doc['chapter']} / {doc['lesson']}\n"
                         f"附图：{attach(doc, bdir, assets)}\n题干：{stem(doc)}")
        plan["ans_batches"].append(finish(bid, bdir, "audit_answers.md", lines, assets, {"qids": qids}))

    edges, docs = sce["edges"], sce["documents"]

    def endpoints(index):
        e = edges[index]
        return e["source_key"], e["target_key"]

    def pair_images(index):
        keys = endpoints(index)
        return keys, {path for k in keys for path in image_paths(docs[k])}

    order = random.Random(20261208).sample(range(len(edges)), len(edges))
    for idx, group in enumerate(pack_groups(order, pair_images, edge_batch_size), 1):
        bid = f"eb{idx:02d}_blind"
        bdir = broot / bid
        bdir.mkdir(parents=True, exist_ok=True)
        keys = list(dict.fromkeys(k for i in group for k in endpoints(i)))
        labels = {key: f"Q{j}" for j, key in enumerate(keys, 1)}
        scopes = {key: sorted(valid_scopes({"parts": [{"scope": s} for s in native_original_scopes(docs[key])]}))
                  for key in keys}
        lines, assets = [f"# 独立有向边盲审 {bid}"], {}
        for key in keys:
            doc = docs[key]
            lines.append(f"## {labels[key]}\n附图：{attach(doc, bdir, assets)}\n题干：{stem(doc)}")
        blind_map = []
        for pos, i in enumerate(group, 1):
            source, target = endpoints(i)
            blind_id = f"B{idx:02d}-{pos:02d}"
            lines.append(f"- {blind_id}: {labels[source]} → {labels[target]}")
            blind_map.append({"blind_id": blind_id, "edge_idx": i,
                              "source_scopes": scopes[source], "target_scopes": scopes[target]})
        plan["edge_batches"].append(finish(bid, bdir, "blind_edges.md", lines, assets, {"blind_map": blind_map}))

    write(broot / "plan.json", plan)
    return plan

def audit_prompt(plan: dict, batch: dict) -> str:
    envelope = {"batch_id": batch["batch_id"], "plan_fingerprint": batch["plan_fingerprint"]}
    if "qids" in batch:
        example = {"qid": batch["qids"][0], "source_ok": "OK", "final_answer": "逐问答案",
                   "note": "关键推导及结论", "status": "usable", "domain": "algebra",
                   "model_id": next(iter(plan["models"])), "curriculum_nodes": [next(iter(plan["nodes"]))]}
        envelope["items"] = [example]
        return (
            f"仅根据附件纯题干与原图独立解答每个 QID：{batch['qids']}。逐问给出数学答案和关键推导。"
            "源题有缺漏、矛盾或题型硬伤时填 source_ok=SOURCE_DEFECT、status=needs_review，并说明具体问题；"
            "否则填 source_ok=OK。status 只能是 usable 或 needs_review，domain 只能是 algebra 或 geometry。"
            "按解法独立选主模型及适用的教材节点，无可确定节点时填空数组。"
            "以下公共分类词表是可选标签，每题分类由题面独立推断。\n"
            f"模型：{json.dumps(plan['models'], ensure_ascii=False)}\n"
            f"教材节点：{json.dumps(plan['nodes'], ensure_ascii=False)}\n"
            "仅输出一个 JSON 对象，逐项覆盖且原样回填批次及指纹。结构示例：\n"
            + json.dumps(envelope, ensure_ascii=False)
        )
    ids = [x["blind_id"] for x in batch["blind_map"]]
    envelope["edges"] = [{"blind_id": ids[0], "tier": "related", "source_scope": "整题",
                          "target_scope": "整题", "note": "简述共同点与边界"}]
    return (
        f"仅根据附件纯题干与原图，按箭头方向独立判定每条边 {ids}。"
        "equivalent 是核心数学结构与求解方法等价，variant 是共享核心方法且有可迁移的变式，"
        "related 是有相关性但不能默认配练，reject 是缺乏配练价值。"
        "概念识记与求解不可互为默认配练；不得要求源题尚未学到的定理；多问题尽量定位相应问位。"
        "问位格式为整题、第（1）问、第（1）问·①等（只可选题面实际有的问位）。"
        "仅输出一个 JSON 对象，逐项覆盖且原样回填批次及指纹。结构示例：\n"
        + json.dumps(envelope, ensure_ascii=False)
    )


def validate_output(data, plan: dict, batch: dict) -> list[dict]:
    bid = batch["batch_id"]
    if (not isinstance(data, dict) or data.get("error") or is_blocked(data)
            or data.get("batch_id") != bid
            or data.get("plan_fingerprint") != batch["plan_fingerprint"]):
        raise ValueError(f"{bid}: wrong batch_id or plan_fingerprint")
    answer = "qids" in batch
    spec = {x["blind_id"]: x for x in batch.get("blind_map", [])}
    ids = batch["qids"] if answer else list(spec)
    rows = data.get("items" if answer else "edges")
    field, kind = ("qid", int) if answer else ("blind_id", str)
    if (not ids or not isinstance(rows, list) or not rows
            or any(not isinstance(r, dict) or type(r.get(field)) is not kind for r in rows)
            or Counter(r[field] for r in rows) != Counter(set(ids))
            or len(rows) != len(ids)):
        raise ValueError(f"{bid}: missing, duplicate or unexpected {field}")

    def need_text(row, name):
        if not isinstance(row.get(name), str) or not row[name].strip():
            raise ValueError(f"{bid}/{row[field]}: missing {name}")

    for row in rows:
        need_text(row, "note")
        if answer:
            for name, choices in (
                ("source_ok", ("OK", "SOURCE_DEFECT")),
                ("status", ("usable", "needs_review")),
                ("domain", ("algebra", "geometry")),
            ):
                if row.get(name) not in choices:
                    raise ValueError(f"{bid}/{row[field]}: invalid {name}")
            if row["source_ok"] == "SOURCE_DEFECT" and row["status"] != "needs_review":
                raise ValueError(f"{bid}/{row[field]}: source defect must need review")
            need_text(row, "final_answer")
            need_text(row, "model_id")
            if row["model_id"] not in plan["models"]:
                raise ValueError(f"{bid}/{row[field]}: unknown model_id")
            nodes = row.get("curriculum_nodes")
            if (not isinstance(nodes, list) or any(not isinstance(n, str) or n not in plan["nodes"] for n in nodes)
                    or len(nodes) != len(set(nodes))):
                raise ValueError(f"{bid}/{row[field]}: invalid curriculum_nodes")
        else:
            if row.get("tier") not in TIERS:
                raise ValueError(f"{bid}/{row[field]}: invalid tier")
            for end in ("source", "target"):
                sc_val = row.get(f"{end}_scope")
                if isinstance(sc_val, str):
                    sc_val = re.sub(r"^第\((\d+)\)问", r"第（\1）问", sc_val.strip())
                    row[f"{end}_scope"] = sc_val
                if not isinstance(sc_val, str) or (
                    sc_val not in spec[row[field]][f"{end}_scopes"]
                    and not re.match(r"^(?:整题|第（\d+）问(?:·\S+)?)$", sc_val)
                ):
                    raise ValueError(f"{bid}/{row[field]}: invalid {end}_scope")
    return rows


async def call_audit_batch(session, bdir: Path, plan: dict, batch: dict, force: bool) -> bool:
    bid = batch["batch_id"]
    out = bdir / "output.json"
    pending = bdir / "pending_task.json"
    fingerprint = batch["plan_fingerprint"]
    if not force and out.is_file():
        try:
            validate_output(read(out), plan, batch)
        except ValueError as exc:
            print(f"[STALE] {bid}: {exc}", flush=True)
        else:
            print(f"[SKIP] {bid} validated", flush=True)
            return True
    if {Path(f).name: digest(Path(f)) for f in batch["upload_files"]} != batch["attachment_sha256"]:
        raise RuntimeError(f"{bid}: attachments changed after planning")
    prompt = audit_prompt(plan, batch)
    for attempt in range(1, 5):
        task = None
        if not force and pending.is_file():
            try:
                cached = read(pending)
            except ValueError:
                cached = None
            if (isinstance(cached, dict) and cached.get("plan_fingerprint") == fingerprint
                    and isinstance(cached.get("task_id"), str)):
                task = cached["task_id"]
        if task:
            data = {"task_id": task, "status": "running"}
        else:
            data = parse_tool_json(await session.call_tool("gemini_run_task", {
                "prompt": prompt, "model": plan["model"], "files": batch["upload_files"], "wait_seconds": 90,
            }))
            task = data.get("task_id")
            if not is_blocked(data) and task and data.get("status") in ("queued", "running"):
                write(pending, {"plan_fingerprint": fingerprint, "task_id": task})
        while not is_blocked(data) and task and data.get("status") in ("queued", "running"):
            data = parse_tool_json(await session.call_tool("gemini_task_result", {
                "task_id": task, "wait_seconds": 90,
            }))
        if is_blocked(data):
            print(f"HARD STOP: blocked on {bid}", flush=True)
            return False
        write(bdir / f"raw_attempt_{attempt}.json", data)
        pending.unlink(missing_ok=True)
        if data.get("status") != "succeeded" or data.get("error"):
            await asyncio.sleep(10)
            continue
        try:
            parsed = extract_json_payload(data.get("text") or "")
            if is_blocked(parsed):
                return False
            validate_output(parsed, plan, batch)
        except (ValueError, TypeError, AttributeError) as exc:
            print(f"[REJECT] {bid} attempt {attempt}: {exc}", flush=True)
            continue
        write(out, parsed)
        print(f"[DONE] {bid}", flush=True)
        return True
    raise RuntimeError(f"Failed audit batch {bid}: no valid result")


async def run_audit_session(session, broot: Path, plan: dict, force: bool = False) -> int:
    data = parse_tool_json(await session.call_tool("gemini_list_task_models", {"refresh": False}))
    if is_blocked(data):
        return 10
    if not data.get("usable") or not any(
        isinstance(entry, dict) and entry.get("name") == plan["model"] and entry.get("available") is True
        for entry in data.get("models") or []
    ):
        print(f"Task-mode model unavailable: {plan['model']}", file=sys.stderr)
        return 3
    for batch in (*plan["ans_batches"], *plan["edge_batches"]):
        if not await call_audit_batch(session, broot / batch["batch_id"], plan, batch, force):
            return 10
    return 0


async def run_audit(w: Path, plan: dict, args) -> int:
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client

    env = dict(os.environ, GEMINI_MCP_PROXY="http://127.0.0.1:7890", GEMINI_MCP_WORKERS="1",
               GEMINI_MCP_MIN_INTERVAL="9.0", PYTHONUTF8="1", PYTHONDONTWRITEBYTECODE="1")
    params = StdioServerParameters(command=str(MCP_PYTHON), args=["-m", "gemini_web_mcp", "serve"],
                                  cwd=str(MCP_PYTHON.parents[2]), env=env)
    async with stdio_client(params) as (reader, writer):
        async with ClientSession(reader, writer) as session:
            await session.initialize()
            return await run_audit_session(session, w / "audit/neon_audit_batches", plan, args.force)


def compare_answer(prof: dict, blind: dict) -> dict:
    html = prof["solution_draft"]["html"]
    match = ANSWER_KEY.search(html)
    expected = html_to_readable(match[1] if match else html).strip()
    def normalize(text):
        return re.sub(r"\s+", "", unicodedata.normalize("NFKC", text)).rstrip(".。")
    if blind["source_ok"] == "SOURCE_DEFECT":
        answer_grade = "SOURCE_DEFECT"
    elif normalize(expected) and normalize(expected) == normalize(blind["final_answer"]):
        answer_grade = "TEXT_MATCH"
    else:
        answer_grade = "REVIEW_TEXT_DIFF" if match else "REVIEW_OPEN_ANSWER"
    prod_models = sorted({part["model_id"] for part in prof["parts"] if part.get("model_id")})
    prod = {"status": prof["status"], "domain": prof["domain"], "model_ids": prod_models,
            "curriculum_nodes": sorted(set(prof["curriculum_nodes"]))}
    diff = [k for k in ("status", "domain", "curriculum_nodes")
            if prod[k] != (sorted(blind[k]) if k == "curriculum_nodes" else blind[k])]
    if blind["model_id"] not in prod_models:
        diff.append("model_id")
    return {
        **blind, "source_key": prof["source_key"], "answer_grade": answer_grade,
        "classify_grade": "DISAGREE" if diff else "AGREE", "production_answer": expected,
        "production_classification": prod, "classification_diff": diff,
        "missed_needs_review": blind["status"] == "needs_review" and prof["status"] == "usable",
    }


def fraction(n: int, d: int) -> str:
    return f"{n}/{d} ({n / d:.2%})" if d else "N/A"


def compile_audit_summary(w: Path, plan: dict, struct_rep: dict) -> dict:
    broot = w / "audit/neon_audit_batches"
    sa, sce, hashes = sample_inputs(w)
    if hashes != plan["sample_sha256"]:
        raise ValueError("Audit samples changed after planning")
    ans, actual_indices = [], []
    blind_by_idx = {}
    for batch in plan["ans_batches"]:
        ans.extend(validate_output(read(broot / batch["batch_id"] / "output.json"), plan, batch))
    for batch in plan["edge_batches"]:
        rows = validate_output(read(broot / batch["batch_id"] / "output.json"), plan, batch)
        by_id = {r["blind_id"]: r for r in rows}
        for entry in batch["blind_map"]:
            i = entry["edge_idx"]
            actual_indices.append(i)
            blind_by_idx[i] = by_id[entry["blind_id"]]
    expected_qids = [int(x["qid"]) for x in sa["items"]]
    if (len(expected_qids) != len(set(expected_qids))
            or Counter(r["qid"] for r in ans) != Counter(expected_qids)
            or Counter(actual_indices) != Counter(range(len(sce["edges"])))):
        raise ValueError("Cross-batch audit coverage mismatch")

    qid_to_key = {int(x["qid"]): x["source_key"] for x in sa["items"]}
    profiles = {p["source_key"]: p for p in read(w / "sidecar.json")["entries"]}
    compared = [compare_answer(profiles[qid_to_key[r["qid"]]], r) for r in ans]
    exact = nearby = prod_def = audit_def = both = scope_ok = 0
    edge_diffs = []
    for i, prod in enumerate(sce["edges"]):
        audit = blind_by_idx[i]
        pt, at = prod["tier"], audit["tier"]
        exact += pt == at
        nearby += abs(TIERS.index(pt) - TIERS.index(at)) <= 1
        prod_def += pt in DEFAULT_TIERS
        audit_def += at in DEFAULT_TIERS
        both += pt in DEFAULT_TIERS and at in DEFAULT_TIERS
        ps = [prod["source_scope"], prod["target_scope"]]
        ats = [audit["source_scope"], audit["target_scope"]]
        scope_ok += ps == ats
        if pt != at or ps != ats:
            edge_diffs.append({"idx": i + 1, "source_key": prod["source_key"], "target_key": prod["target_key"],
                               "kind": "scope_only_mismatch" if pt == at else "tier_mismatch",
                               "prod": [pt, *ps], "audit": [at, *ats], "note": audit["note"]})
    n = len(sce["edges"])
    evidence = "纯题干+原图真盲判"
    summary = {
        "wave": w.name, "evidence": evidence, "deterministic_ok": struct_rep["deterministic_ok"],
        "structural": struct_rep,
        "answer_grades": dict(Counter(r["answer_grade"] for r in compared)),
        "classify_grades": dict(Counter(r["classify_grade"] for r in compared)),
        "answer_issues": [r for r in compared if r["answer_grade"] != "TEXT_MATCH" or r["classification_diff"]],
        "edge_metrics": {"total": n, "exact": fraction(exact, n), "within_1_tier": fraction(nearby, n),
                         "default_precision": fraction(both, prod_def), "default_recall": fraction(both, audit_def),
                         "scope_exact": fraction(scope_ok, n)},
        "edge_diffs": edge_diffs,
    }

    def cell(value):
        return str(value).replace("|", r"\|").replace("\n", "<br>")

    lines = [f"# {w.name} 跨模型独立盲审", ""]
    if not struct_rep["deterministic_ok"]:
        lines.extend(["**阻断：确定性机械门禁失败（本次启用了 --allow-mech-fail）**", ""])
    lines.extend([
        f"- 证据口径：{evidence}。分类和答案对照均在本机完成。",
        f"- 全波机械检查：题目 {struct_rep['profiles']}，边 {struct_rep['edges']}，硬错误类别 {struct_rep['error_types']}。",
        f"- 样本：答案与分类 {len(ans)} 题，有向边 {n} 条。",
        f"- 答案文本对照：{summary['answer_grades']}；分类对照：{summary['classify_grades']}。",
        "- 答案文本不同及开放解答进入数学复核。文本匹配只确认最终答案文本相同，开放题需核对证明及等价表达。"
        "多问任务的题级主模型与生产分问主模型集合比较。",
        "", "## 答案、分类及漏标复核明细", "",
        "| QID / 题目 | 答案状态 | 生产答案 | 盲算答案及关键结论 | 分类差异 | 漏标 needs_review |",
        "| --- | --- | --- | --- | --- | --- |",
    ])
    for r in summary["answer_issues"]:
        classification = [
            f"{k}: {r['production_classification'][('model_ids' if k == 'model_id' else k)]} → {r[k]}"
            for k in r["classification_diff"]
        ]
        columns = (f"Q{r['qid']} / {r['source_key']}", r["answer_grade"], r["production_answer"],
                   f"{r['final_answer']} / {r['note']}", "；".join(classification),
                   "是" if r["missed_needs_review"] else "")
        lines.append("| " + " | ".join(map(cell, columns)) + " |")
    lines.extend(["", "## 边盲判指标", ""])
    lines.extend(f"- {k}：{v}" for k, v in summary["edge_metrics"].items())
    lines.extend(["", "## 边差异整改清单", "",
                  "| 边 | 差异类型 | 生产档位和问位 | 盲判档位和问位 | 依据 |",
                  "| --- | --- | --- | --- | --- |"])
    for d in edge_diffs:
        cols = (f"E{d['idx']:02d} {d['source_key']} → {d['target_key']}", d["kind"],
                d["prod"], d["audit"], d["note"])
        lines.append("| " + " | ".join(map(cell, cols)) + " |")
    write(w / "audit/web_carbon_blind_audit.json", summary)
    (w / "audit/audit_web_carbon.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    return summary


def main() -> None:
    ap = cli()
    ap.add_argument("--model", default=MODEL)
    ap.add_argument("--force", action="store_true")
    ap.add_argument("--pack-only", action="store_true")
    ap.add_argument("--allow-mech-fail", action="store_true")
    args = ap.parse_args()

    if not args.pack_only and importlib.util.find_spec("mcp") is None:
        if Path(sys.executable).resolve() == MCP_PYTHON.resolve():
            raise RuntimeError("mcp dependency unavailable")
        sys.exit(subprocess.call([MCP_PYTHON, "-B", "-X", "utf8", __file__, *sys.argv[1:]]))

    w = wave(args.wave)
    struct_rep = deterministic_structural_audit(w)
    if not struct_rep["deterministic_ok"] and not args.allow_mech_fail:
        sys.exit("Deterministic preflight failed. See structural_preflight.json and audit_web_carbon.md.")
    if args.pack_only:
        pack_blind_audit_batches(w, model=args.model)
        return

    with lock(GEMINI_LOCK):
        plan = pack_blind_audit_batches(w, model=args.model)
        rc = asyncio.run(run_audit(w, plan, args))
        if rc == 0:
            summary = compile_audit_summary(w, plan, struct_rep)
            print("Audit summary:", json.dumps({k: summary[k] for k in (
                "answer_grades", "classify_grades", "edge_metrics")}, ensure_ascii=False), flush=True)
    sys.exit(rc)


if __name__ == "__main__":
    main()

