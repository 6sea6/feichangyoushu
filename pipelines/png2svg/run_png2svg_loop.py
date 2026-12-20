"""Fixed PNG → Gemini Drawer → TeX/Edge → independent Gemini Judge loop."""

from __future__ import annotations

import argparse
import asyncio
from collections import deque
from contextlib import contextmanager
import hashlib
import inspect
import os
from pathlib import Path
import shutil
import sqlite3
import sys
import time

# Keep local imports from producing bytecode outside the scratch directory.
sys.dont_write_bytecode = True

from PIL import Image

import gemini_client as gemini
from gemini_client import read_json, write_json
import prompts
import tikz_compiler as compiler

MODEL = "gemini-neon-task"
BANK = compiler.PROJECT / "dev-runtime/test-data/workspace"
LOCK = compiler.PROJECT / ".build/.gemini_web.lock"
DEFAULT_ASSET_CATALOG = Path("F:/LAB/AGENT/antigravity/asset_catalog/catalog.sqlite")


@contextmanager
def lock(path):
    # Same exclusive PID-file protocol as pipelines/retrieval_v2/common.py, without its
    # module-level redirection of tempfile to the D: drive.
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("x", encoding="ascii") as handle:
        handle.write(str(os.getpid()))
    try:
        yield
    finally:
        path.unlink()


def sha256(file):
    with file.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def bank_snapshot():
    return {"bank_sha256": sha256(BANK / "bank.sqlite3"),
            "asset_count": sum(path.is_file() for path in (BANK / "assets").rglob("*"))}


def load_items(args):
    if args.manifest:
        if any(value is not None for value in (args.png, args.question, args.skill, args.qid)):
            raise ValueError("Use --manifest or all four single-image arguments")
        rows = read_json(args.manifest)
        base = args.manifest.resolve().parent
    else:
        if any(value is None for value in (args.png, args.question, args.skill, args.qid)):
            raise ValueError("Single-image mode requires --png --question --skill --qid")
        rows = [{"qid": args.qid, "png_path": args.png, "question_md_path": args.question, "skill_md_path": args.skill}]
        base = Path.cwd()
    items, ids = [], set()
    for row in rows:
        qid = row["qid"]
        if type(qid) is not int or qid < 1 or qid in ids:
            raise ValueError(f"Question IDs must be unique positive integers: {qid!r}")
        ids.add(qid)
        files = {key: (base / row[key]).resolve(strict=True) for key in
                 ("png_path", "question_md_path", "skill_md_path")}
        if not all(path.is_file() for path in files.values()):
            raise ValueError(f"Q{qid}: an input is not a regular file")
        items.append({"qid": qid, **files, "desc": row.get("desc", ""),
                      "hashes": {key: sha256(path) for key, path in files.items()}})
    if not items:
        raise ValueError("Empty manifest")
    return items


def paths_for(work, qid):
    folder = work / f"Q{qid}"
    return folder, folder / "item_state.json"


def compute_dhash64(image_path: Path) -> tuple[str, float]:
    """Compute scan-border-resilient 64-bit horizontal gradient dHash & aspect ratio matching asset_catalog.py."""
    with Image.open(image_path) as opened:
        rgba = opened.convert("RGBA")
        rgb = Image.alpha_composite(Image.new("RGBA", rgba.size, "white"), rgba).convert("RGB")
        gray = rgb.convert("L")
    bbox = gray.point(lambda v: 255 if v < 250 else 0).getbbox()
    if bbox is not None and (bbox[2] - bbox[0]) >= 8 and (bbox[3] - bbox[1]) >= 8:
        gray = gray.crop(bbox)
    aspect_ratio = round(gray.width / float(max(1, gray.height)), 6)
    small = gray.resize((9, 8), Image.Resampling.LANCZOS)
    px = small.tobytes()
    bits = 0
    for row in range(8):
        offset = row * 9
        for col in range(8):
            bits = (bits << 1) | (1 if px[offset + col] < px[offset + col + 1] else 0)
    return f"{bits:016x}", aspect_ratio


def _dhash_hamming(a: str | None, b: str | None) -> int | None:
    if not a or not b:
        return None
    try:
        return (int(str(a).strip(), 16) ^ int(str(b).strip(), 16)).bit_count()
    except ValueError:
        return None


def lookup_asset_catalog(
    catalog_path: Path | None,
    png_path: Path,
    source_sha256: str,
    *,
    mode: str = "svg",
    max_hamming: int = 6,
) -> dict | None:
    """Read-only lookup in cross-package SQLite asset catalog (Tier 1 exact SHA-256, Tier 2 dHash seed)."""
    if catalog_path is None:
        return None
    path = Path(catalog_path).expanduser().resolve()
    if not path.is_file():
        return None
    try:
        conn = sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)
        conn.execute("PRAGMA query_only = ON")
        conn.execute("PRAGMA busy_timeout = 10000")
        conn.row_factory = sqlite3.Row
    except sqlite3.Error:
        return None
    try:
        cur = conn.execute(
            "SELECT source_sha256, mode, dhash64, aspect_ratio, approved_asset_sha256, "
            "candidate_path, tex_source_path, processing_receipt_path, redraw_method, "
            "self_check_notes, approval_source, updated_at "
            "FROM assets WHERE source_sha256 = ? AND mode = ?",
            (source_sha256, mode),
        )
        row = cur.fetchone()
        if row is not None:
            rec = dict(row)
            cand = Path(rec["candidate_path"]) if rec.get("candidate_path") else None
            tex_p = Path(rec["tex_source_path"]) if rec.get("tex_source_path") else None
            tex_text = tex_p.read_text(encoding="utf-8") if (tex_p and tex_p.is_file()) else ""
            if (
                cand
                and cand.is_file()
                and rec.get("approved_asset_sha256")
                and sha256(cand) == rec["approved_asset_sha256"]
                and (rec.get("approval_source") or "").strip()
                and (rec.get("self_check_notes") or "").strip()
            ):
                if mode == "svg":
                    compiler.validate_svg(cand.read_bytes())
                return {
                    "tier": "exact",
                    "row": rec,
                    "candidate_path": cand,
                    "tex_source_path": tex_p if (tex_p and tex_p.is_file()) else None,
                    "anchor_tex_text": tex_text,
                }
            if tex_text:
                return {
                    "tier": "exact_seed",
                    "row": rec,
                    "candidate_path": None,
                    "tex_source_path": tex_p,
                    "anchor_tex_text": tex_text,
                }

        # Tier 2: perceptual dHash similarity -> seed anchor_tex_text ONLY (never blind auto-approve!).
        query_hash, query_ar = compute_dhash64(png_path)
        cur = conn.execute(
            "SELECT source_sha256, mode, dhash64, aspect_ratio, approved_asset_sha256, "
            "candidate_path, tex_source_path, approval_source, updated_at "
            "FROM assets WHERE mode = ? AND dhash64 IS NOT NULL AND tex_source_path IS NOT NULL",
            (mode,),
        )
        best_hit = None
        for cand_row in cur.fetchall():
            rec = dict(cand_row)
            dist = _dhash_hamming(query_hash, rec.get("dhash64"))
            if dist is None or dist > max_hamming:
                continue
            cand_ar = rec.get("aspect_ratio")
            if isinstance(cand_ar, (int, float)) and cand_ar > 0:
                ratio = min(query_ar, float(cand_ar)) / max(query_ar, float(cand_ar))
                if ratio < 0.80:
                    continue
            tex_p = Path(rec["tex_source_path"])
            if not tex_p.is_file():
                continue
            rank_key = (dist, -(len(rec.get("updated_at") or "")))
            if best_hit is None or rank_key < best_hit[0]:
                best_hit = (rank_key, dist, rec, tex_p)
        if best_hit is not None:
            _, dist, rec, tex_p = best_hit
            return {
                "tier": "perceptual_seed",
                "hamming": dist,
                "row": rec,
                "candidate_path": None,
                "tex_source_path": tex_p,
                "anchor_tex_text": tex_p.read_text(encoding="utf-8"),
            }
    except (sqlite3.Error, OSError, compiler.CandidateError):
        return None
    finally:
        conn.close()
    return None


def _publish_catalog_exact(work: Path, qid: int, hit: dict, state: dict) -> None:
    final = work / "final"
    final.mkdir(exist_ok=True)
    cand = hit["candidate_path"]
    dest_svg = final / f"Q{qid}.svg"
    tmp_svg = dest_svg.with_suffix(".svg.tmp")
    shutil.copyfile(cand, tmp_svg)
    tmp_svg.replace(dest_svg)
    tex_p = hit.get("tex_source_path")
    dest_tex = final / f"Q{qid}.tex"
    if tex_p and tex_p.is_file():
        tmp_tex = dest_tex.with_suffix(".tex.tmp")
        shutil.copyfile(tex_p, tmp_tex)
        tmp_tex.replace(dest_tex)
    else:
        dest_tex.unlink(missing_ok=True)
    row = hit["row"]
    state["catalog_reused"] = {
        "tier": "exact",
        "source_sha256": row["source_sha256"],
        "approved_asset_sha256": row["approved_asset_sha256"],
        "candidate_path": str(cand),
        "tex_source_path": str(tex_p) if tex_p else None,
        "approval_source": row.get("approval_source"),
        "self_check_notes": row.get("self_check_notes"),
    }
    state["best_round"] = "catalog"
    state["complete"] = True


def initialize(item, work, args):
    qid = item["qid"]
    folder, checkpoint = paths_for(work, qid)
    if args.force and checkpoint.exists() and read_json(checkpoint)["complete"]:
        archive = work / "archive"
        archive.mkdir(exist_ok=True)
        folder.replace(archive / f"Q{qid}-{time.time_ns()}")
    folder.mkdir(exist_ok=True)
    spec = {key: str(item[key]) for key in ("png_path", "question_md_path", "skill_md_path")}
    if getattr(args, "family_contract", None):
        spec["family_contract"] = read_json(args.family_contract)
    spec.update(hashes=item["hashes"], model=args.model, judge_model=args.judge_model,
                max_rounds=args.max_rounds, prompt_version=prompts.PROMPT_VERSION)
    if checkpoint.exists():
        state = read_json(checkpoint)
        if state["spec"] != spec:
            raise ValueError(f"Q{qid}: input or model configuration differs from the checkpoint")
    else:
        state = {"qid": qid, "desc": item["desc"], "spec": spec,
                 "complete": False, "rounds": [], "best_round": None,
                 "source_bytes": item["png_path"].stat().st_size}
        catalog_path = getattr(args, "asset_catalog", None)
        if catalog_path and not args.force:
            hit = lookup_asset_catalog(catalog_path, item["png_path"], item["hashes"]["png_path"], mode="svg")
            if hit is not None:
                if hit["tier"] == "exact" and not spec.get("family_contract"):
                    _publish_catalog_exact(work, qid, hit, state)
                elif hit.get("anchor_tex_text"):
                    # Seed Drawer R1 with verified reference TeX; NEVER blind-approve perceptual matches!
                    state["catalog_seed"] = {
                        "tier": hit["tier"],
                        "hamming": hit.get("hamming"),
                        "source_sha256": hit["row"]["source_sha256"],
                        "tex_source_path": str(hit["tex_source_path"]) if hit.get("tex_source_path") else None,
                    }
                    state["catalog_anchor_tex_text"] = hit["anchor_tex_text"]
        write_json(checkpoint, state)
    return folder, checkpoint, state


async def task(client, record, phase, folder, prompt, files, model, conversation_id=None, *, upload_mode=None):
    journal = folder / f"{phase}.json"
    kwargs = {"pending_path": journal}
    if upload_mode is not None and "upload_mode" in inspect.signature(client.run_task).parameters:
        kwargs["upload_mode"] = upload_mode
    reply = await client.run_task(prompt, files, model, conversation_id, **kwargs)
    gemini.check_blocked(reply)
    audit = read_json(journal)
    record.setdefault("tasks", {})[phase] = {
        key: reply[key] for key in (
            "task_id", "status", "conversation_id", "model",
            "run_seconds", "generation_seconds", "first_active_at", "last_active_at",
            "linked_drive_files", "upload_routing", "error",
        ) if key in reply
    } | {key: audit[key] for key in ("elapsed_seconds", "credit_delta") if key in audit}
    return reply


async def _review_once(
    client,
    record,
    folder,
    qid,
    number,
    files,
    model,
    question_text,
    *,
    family_contract,
    upload_mode,
    phase_prefix,
    forbidden_ids,
):
    reply = await task(
        client, record, phase_prefix, folder,
        prompts.judge(qid, number, question_text=question_text, family_contract=family_contract),
        files, model, upload_mode=upload_mode,
    )
    if reply.get("status") != "succeeded":
        return None, f"Judge request: {gemini.error_message(reply)}", None
    judge_id = reply.get("conversation_id")
    if not judge_id:
        return None, "Judge did not return an independent conversation ID", None
    if judge_id in forbidden_ids:
        return None, "Judge returned a non-independent conversation ID", judge_id
    try:
        return prompts.parse_judge(reply.get("text") or "", qid, number), None, judge_id
    except ValueError as exc:
        record[f"{phase_prefix}_format_error"] = str(exc)
        fixed = await task(
            client, record, f"{phase_prefix}_format_fix", folder,
            prompts.judge_repair(qid, number, str(exc)),
            [], model, judge_id,
        )
        if fixed.get("status") != "succeeded":
            return None, f"Judge JSON correction request: {gemini.error_message(fixed)}", judge_id
        if fixed.get("conversation_id") != judge_id:
            return None, "Judge JSON correction did not return the same review conversation", judge_id
        try:
            return prompts.parse_judge(fixed.get("text") or "", qid, number), None, judge_id
        except ValueError as invalid:
            return None, f"Invalid Judge JSON after one correction: {invalid}", judge_id


async def review(
    client,
    record,
    folder,
    qid,
    number,
    files,
    model,
    drawer_id,
    question_text="",
    *,
    family_contract=None,
    upload_mode=None,
):
    forbidden = {drawer_id} if drawer_id else set()
    judgment, error, first_judge_id = await _review_once(
        client, record, folder, qid, number, files, model, question_text,
        family_contract=family_contract, upload_mode=upload_mode,
        phase_prefix="judge", forbidden_ids=forbidden,
    )
    if judgment is not None:
        return judgment, None
    # Retry ONE fresh independent Judge on the same compare.png rather than feeding a
    # Judge parse/extraction failure back into Drawer and triggering an unnecessary redraw.
    record["judge_first_error"] = error
    retry_forbidden = set(forbidden)
    if first_judge_id:
        retry_forbidden.add(first_judge_id)
    judgment2, error2, _ = await _review_once(
        client, record, folder, qid, number, files, model, question_text,
        family_contract=family_contract, upload_mode=upload_mode,
        phase_prefix="judge_retry", forbidden_ids=retry_forbidden,
    )
    if judgment2 is not None:
        return judgment2, None
    return None, f"{error} | Retry: {error2}"


def rank(record):
    judgment = record.get("judge") or {}
    return (record.get("local", {}).get("svg_ok", False), prompts.VERDICT_RANK.get(judgment.get("verdict"), 0),
            judgment.get("score_100", -1), record["round"])


def publish_final(folder, state, work):
    best = max((record for record in state["rounds"] if rank(record)[0]), key=rank, default=None)
    final = work / "final"
    final.mkdir(exist_ok=True)
    for ext in ("svg", "tex"):
        destination = final / f"Q{state['qid']}.{ext}"
        if best is None:
            destination.unlink(missing_ok=True)
        else:
            temp = destination.with_suffix(f".{ext}.tmp")
            shutil.copyfile(folder / f"round{best['round']}" / f"figure.{ext}", temp)
            temp.replace(destination)
    state["best_round"] = best["round"] if best else None
    state["complete"] = True


async def run_item(client, folder, checkpoint, state, work, runtime, compile_one, compile_lock=None):
    qid, spec = state["qid"], state["spec"]
    if state["complete"]:
        if state.get("catalog_reused"):
            print(f"Q{qid} complete; exact asset-catalog match reused", flush=True)
        else:
            print(f"Q{qid} complete; checkpoint reused", flush=True)
        return
    png, question, skill = (Path(spec[key]) for key in ("png_path", "question_md_path", "skill_md_path"))
    family_contract = spec.get("family_contract")
    anchor_tex_text = spec.get("anchor_tex_text") or state.get("catalog_anchor_tex_text") or ""
    question_text = question.read_text(encoding="utf-8-sig")
    skill_text = skill.read_text(encoding="utf-8-sig")
    svg_upload_mode = "drive" if getattr(client, "drive_enabled", False) else None
    for number in range(1, spec["max_rounds"] + 1):
        if len(state["rounds"]) < number:
            state["rounds"].append({"round": number})
            write_json(checkpoint, state)
        record = state["rounds"][number - 1]
        if not record.get("complete"):
            print(f"Q{qid} round {number}", flush=True)
            target = folder / f"round{number}"
            target.mkdir(exist_ok=True)
            prior = state["rounds"][number - 2] if number > 1 else None
            conversation = state.get("drawer_conversation")
            prior_tex_text = ""
            prev_ok = False
            prev_compare = None
            if prior:
                previous = folder / f"round{number - 1}"
                prev_compare = previous / "compare.png"
                prev_ok = bool((prior.get("local") or {}).get("svg_ok")) and prev_compare.is_file()
                prior_tex = previous / "figure.tex"
                if prior_tex.is_file():
                    prior_tex_text = prior_tex.read_text(encoding="utf-8")
            # Keep every Gemini call to at most 1 image upload (inlining plain-text
            # question/skill/tex into the prompt) to stay well within ProcessFile limits.
            if prior is None:
                drawer_files = [png]
                drawer_prompt = prompts.drawer(qid, number, None, False,
                                               question_text=question_text, skill_text=skill_text,
                                               family_contract=family_contract, anchor_tex_text=anchor_tex_text)
                fresh_files = [png]
                fresh_prompt = drawer_prompt
            else:
                fresh_files = [prev_compare] if prev_ok else [png]
                fresh_prompt = prompts.drawer(qid, number, prior, True,
                                              question_text=question_text, skill_text=skill_text,
                                              prior_tex_text=prior_tex_text,
                                              family_contract=family_contract, anchor_tex_text=anchor_tex_text)
                if conversation:
                    drawer_files = [prev_compare] if prev_ok else []
                    drawer_prompt = prompts.drawer(qid, number, prior, False, family_contract=family_contract)
                else:
                    drawer_files = fresh_files
                    drawer_prompt = fresh_prompt
            reply = await task(
                client, record, "drawer", target, drawer_prompt,
                drawer_files, spec["model"], conversation,
                upload_mode=(svg_upload_mode if drawer_files else None),
            )
            if conversation and gemini.continuation_error(reply):
                reply = await task(
                    client, record, "drawer_fresh", target, fresh_prompt,
                    fresh_files, spec["model"],
                    upload_mode=(svg_upload_mode if fresh_files else None),
                )
            if "local" not in record:
                if reply.get("status") == "succeeded":
                    if compile_lock is None:
                        record["local"] = await asyncio.to_thread(
                            compile_one, qid, number, png, reply.get("text") or "", target, runtime
                        )
                    else:
                        async with compile_lock:
                            record["local"] = await asyncio.to_thread(
                                compile_one, qid, number, png, reply.get("text") or "", target, runtime
                            )
                else:
                    record["local"] = {"svg_ok": False, "compile_ok": False,
                                       "failure": f"Drawer request: {gemini.error_message(reply)}"}
                write_json(target / "local_result.json", record["local"])
                write_json(checkpoint, state)
            if record["local"]["svg_ok"]:
                print(f"  Q{qid} round {number}: Edge validated, sending independent Judge", flush=True)
                judgment, error = await review(
                    client, record, target, qid, number,
                    [target / "compare.png"],
                    spec["judge_model"], reply.get("conversation_id"),
                    question_text=question_text, family_contract=family_contract,
                    upload_mode=svg_upload_mode,
                )
                if judgment:
                    record["judge"] = judgment
                    write_json(target / "judge_result.json", judgment)
                else:
                    record["judge_error"] = error
            if reply.get("status") == "succeeded":
                state["drawer_conversation"] = reply.get("conversation_id")
            elif "drawer_fresh" in record.get("tasks", {}):
                state["drawer_conversation"] = None
            record["complete"] = True
            write_json(checkpoint, state)
            print(f"  Q{qid} round {number}: " + ((record.get("judge") or {}).get("verdict")
                  or record.get("judge_error") or record["local"].get("failure", "")), flush=True)
        if (record.get("judge") or {}).get("verdict") == "PASS":
            break
        if record.get("local", {}).get("svg_ok") and record.get("judge_error") and not record.get("judge"):
            # Do not feed a persistent Judge parse/transport error into Drawer to mutate a valid SVG.
            break
    publish_final(folder, state, work)
    write_json(checkpoint, state)


async def run_all(args, connect=gemini.connect, compile_one=compiler.compile_round):
    from build_compare_html import build_html

    items = load_items(args)
    work = args.work_dir.resolve()
    if not work.is_relative_to(compiler.SCRATCH.resolve()):
        raise ValueError(f"--work-dir must be under {compiler.SCRATCH}")
    html = args.html_out.resolve()
    allowed_roots = (work, compiler.SCRATCH.resolve(), (compiler.PROJECT / "qa").resolve())
    if not any(html.is_relative_to(root) for root in allowed_roots):
        raise ValueError(f"--html-out must be under the run directory, {compiler.SCRATCH}, or {compiler.PROJECT / 'qa'}")
    if html.suffix.lower() != ".html":
        raise ValueError("--html-out must have the .html extension")
    runtime = work / "runtime"
    compiler.configure_runtime(runtime)
    sentinel = work / "blocked.json"
    concurrency = getattr(args, "concurrency", 1)
    summary = {"status": "running", "before": bank_snapshot(), "models": [args.model, args.judge_model],
               "concurrency": concurrency,
               "started_at": time.strftime("%Y-%m-%d %H:%M:%S"), "html": str(html)}
    fingerprint = work / "bank_before.json"
    if fingerprint.exists():
        summary["original_before"] = read_json(fingerprint)
    else:
        write_json(fingerprint, summary["before"])
    code = 0
    try:
        if sentinel.exists():
            raise gemini.GeminiBlockedError(read_json(sentinel)["message"])
        run_items = [initialize(item, work, args) for item in items]
        if any(not state["complete"] for _, _, state in run_items):
            input_roots = {work, *(item[key].parent for item in items for key in
                                   ("png_path", "question_md_path", "skill_md_path"))}
            connect_kwargs = {}
            if "workers" in inspect.signature(connect).parameters:
                connect_kwargs["workers"] = concurrency
            async with connect(runtime, input_roots, **connect_kwargs) as client:
                try:
                    account = await client.list_models()
                    available = {model["name"] for model in account["models"] if model.get("available") is True}
                    if missing := set(summary["models"]) - available:
                        raise gemini.GeminiError(f"Requested Task-mode model unavailable: {sorted(missing)}")
                    summary["credits_before"] = gemini.credit_snapshot(account)
                    print(f"Gemini preflight passed (concurrency={concurrency})", flush=True)
                    if concurrency <= 1:
                        for folder, checkpoint, state in run_items:
                            await run_item(client, folder, checkpoint, state, work, runtime, compile_one)
                    else:
                        sentinel_lock = asyncio.Lock()
                        pending = deque()
                        for entry in run_items:
                            if entry[2]["complete"]:
                                tag = "exact asset-catalog match reused" if entry[2].get("catalog_reused") else "checkpoint reused"
                                print(f"Q{entry[2]['qid']} complete; {tag}", flush=True)
                            else:
                                pending.append(entry)
                        errors = []

                        async def worker_loop():
                            while pending:
                                if sentinel.exists() or errors or getattr(client, "_blocked_error", None) is not None:
                                    pending.clear()
                                    return
                                folder, checkpoint, state = pending.popleft()
                                try:
                                    await run_item(client, folder, checkpoint, state, work, runtime, compile_one)
                                except gemini.GeminiBlockedError as exc:
                                    client._blocked_error = exc
                                    async with sentinel_lock:
                                        if not sentinel.exists():
                                            write_json(sentinel, {"message": str(exc),
                                                                  "when": time.strftime("%Y-%m-%d %H:%M:%S")})
                                    pending.clear()
                                    return
                                except Exception as exc:
                                    errors.append(exc)
                                    pending.clear()
                                    return

                        worker_count = min(concurrency, max(1, len(pending)))
                        await asyncio.gather(*(worker_loop() for _ in range(worker_count)))
                        if errors and not sentinel.exists():
                            raise errors[0]
                except gemini.GeminiBlockedError as exc:
                    # Catch inside the async stdio context before AnyIO wraps the exception.
                    if not sentinel.exists():
                        write_json(sentinel, {"message": str(exc), "when": time.strftime("%Y-%m-%d %H:%M:%S")})
            if sentinel.exists():
                raise gemini.GeminiBlockedError(read_json(sentinel)["message"])
        summary["status"] = "complete"
    except gemini.GeminiBlockedError as exc:
        summary.update(status="blocked", error=str(exc))
        print(f"HARD STOP: {exc}", file=sys.stderr, flush=True)
        code = 10
    except Exception as exc:
        summary.update(status="error", error=str(exc))
        raise
    finally:
        summary["after"] = bank_snapshot()
        summary["finished_at"] = time.strftime("%Y-%m-%d %H:%M:%S")
        summary["items"] = [read_json(checkpoint) for item in items
                            if (checkpoint := paths_for(work, item["qid"])[1]).is_file()]
        summary["complete_count"] = sum(item["complete"] for item in summary["items"])
        summary["vector_count"] = sum(item["best_round"] is not None for item in summary["items"])
        summary["catalog_reused_count"] = sum(bool(item.get("catalog_reused")) for item in summary["items"])
        summary["pass_count"] = sum((record.get("judge") or {}).get("verdict") == "PASS"
                                    for item in summary["items"] for record in item["rounds"])
        if summary["after"] != summary["before"] or summary["after"] != summary.get("original_before", summary["before"]):
            summary["bank_integrity_mismatch"] = True
            code = code or 4
        write_json(work / "run_summary.json", summary)
        if summary["items"]:
            build_html(summary, work, html, args.whitelist_json)
    return code


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("manifest", "png", "question", "skill", "whitelist-json"):
        parser.add_argument(f"--{name}", type=Path)
    parser.add_argument("--family-contract", type=Path)
    parser.add_argument("--asset-catalog", type=Path,
                        help=f"Optional cross-package SQLite asset catalog (e.g. {DEFAULT_ASSET_CATALOG}) for exact SHA-256 reuse & dHash TeX seeding")
    parser.add_argument("--qid", type=int)
    parser.add_argument("--work-dir", type=Path, required=True)
    parser.add_argument("--html-out", type=Path, required=True)
    parser.add_argument("--max-rounds", type=int, choices=(1, 2, 3), default=3)
    parser.add_argument("--concurrency", type=int, choices=(1, 2, 3, 4, 5, 6), default=1,
                        help="Concurrent question slots inside one MCP process (isolated per-folder compilation runs in parallel)")
    parser.add_argument("--model", default=MODEL)
    parser.add_argument("--judge-model", default=MODEL)
    parser.add_argument("--force", action="store_true", help="Archive and rerun completed items")
    return parser.parse_args(argv)


def main():
    args = parse_args()
    with lock(LOCK):
        return asyncio.run(run_all(args))


if __name__ == "__main__":
    sys.exit(main())
