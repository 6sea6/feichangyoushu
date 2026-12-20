"""Script-first Gemini Web Answer Audit, Rewrite, TikZ Figure & Native Validation Pipeline.

Designed for minimal AI participation and maximum deterministic script automation:
  - init         : Online SQLite snapshot + full-bank native Rust validate + soft/aux/MathML triage (0 AI)
  - pack         : Deterministic MathML-only auto-fix (0 AI) + compact Gemini Web audit batches (0 AI)
  - run-audit    : Gemini Web audit & rewrite via WebGeminiTransport with strict inline Rust/soft QA
  - draw-figures : Gemini Web TikZ drawing + local XeLaTeX/dvisvgm/SVGO/flattener + fresh Gemini Judge
  - assemble     : Re-inject kept SVGs, embed flattened TikZ SVGs, strict native validate + isolated import + diff HTML (0 AI)
  - apply-live   : Backup live DB, source-bound validate, double idempotent import, WAL checkpoint & integrity check (0 AI)
  - status       : Compact JSON progress report across all stages (0 AI)
"""
from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
from datetime import datetime
import gzip
import hashlib
from html import escape as html_escape
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess
import sys
import threading
from typing import Any

PIPE_DIR = Path(__file__).resolve().parent
if str(PIPE_DIR) not in sys.path:
    sys.path.insert(0, str(PIPE_DIR))

import answers as ans_mod
from common import BINDINGS, EXE, GEMINI_LOCK, PROJECT, digest, read, write

DEFAULT_WORKSPACE = PROJECT / "dev-runtime/test-data/workspace"
from math_text import html_to_readable
from prepare_package_batch import (
    extract_ordered_page_assets,
    render_approved_assets_to_png,
    resolve_global_png_cache_dir,
)
from scopes import native_original_scopes
from web_runner import (
    DEFAULT_MODEL,
    ReplayTransport,
    TransportBlockedError,
    TransportJob,
    WebGeminiTransport,
    extract_json_payload,
)

RULES_PATH = PIPE_DIR / "ANSWER_RULES_V2.md"
TIKZ_SKILL_PATH = PROJECT / "pipelines/png2svg/latex_tikz_skill.md"
KEEP_SVG_RE = re.compile(r"<!--\s*KEEP_EXISTING_SVG\s*:\s*(\d+)\s*-->", re.I)
BROADER_AUX_RE = re.compile(
    r"辅助线|连接\s*[A-Z]{2}|连结\s*[A-Z]{2}|作\s*[A-Z]{2}\s*(?:⊥|∥|垂直|平行)"
    r"|过(?:点\s*)?[A-Z][^\n，。；;.]{0,14}(?:作|画)"
    r"|延长\s*[A-Z]{2}|截取\s*[A-Z]{2}|取\s*[A-Z]{2}\s*的中点"
    r"|作[^\n，。；;.]{0,10}(?:的高|垂线|平行线|对称点|角平分线|垂直平分线|中线|中位线)"
    r"|如图[①②③④\d]?(?:所示)?[，,]?\s*(?:作|连接|连结|延长|过|取)"
)
DUMMY_SVG = (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" '
    'data-print-role="diagram" data-print-complexity="simple"><path d="M0 0L10 10"/></svg>'
)
CHUNK_MAX_BYTES = 13 * 1024 * 1024  # Safely below native 16 MiB sidecar limit
DEFAULT_CONCURRENCY = 3
MAX_CONCURRENCY = 6


def _parse_concurrency(value: int) -> int:
    n = int(value)
    if n < 1 or n > MAX_CONCURRENCY:
        raise ValueError(f"--concurrency must be between 1 and {MAX_CONCURRENCY}, got {value!r}")
    return n


def _load_embed_module():
    path = PIPE_DIR / "02c_embed_wave_tikz.py"
    spec = importlib.util.spec_from_file_location("_audit_embed_tikz", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Cannot load {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _load_tikz_compiler():
    path = PROJECT / "pipelines/png2svg/tikz_compiler.py"
    spec = importlib.util.spec_from_file_location("_audit_tikz_compiler", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Cannot load {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def decode_db_payload(val: Any) -> Any:
    if val is None:
        return None
    if isinstance(val, bytes):
        if val[:2] == b"\x1f\x8b":
            val = gzip.decompress(val)
        val = val.decode("utf-8")
    return json.loads(val)


def canonical_sha256(obj: Any) -> str:
    raw = json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(raw).hexdigest()


def run_native_cli(args: list[str], *, check: bool = True) -> dict[str, Any]:
    cmd = [str(EXE), *args]
    proc = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8")
    if proc.returncode != 0:
        if check:
            raise RuntimeError(f"Native CLI failed ({proc.returncode}): {cmd}\nSTDERR: {proc.stderr.strip()}")
        return {"_ok": False, "returncode": proc.returncode, "stderr": proc.stderr.strip(), "stdout": proc.stdout.strip()}
    return json.loads(proc.stdout)


def snapshot_workspace_db(source_ws: Path, isolated_ws: Path) -> Path:
    """Safely snapshot SQLite DB via online backup API (works even if desktop app is open)."""
    src_db = source_ws / "bank.sqlite3"
    if not src_db.is_file():
        raise FileNotFoundError(f"Missing source DB: {src_db}")
    isolated_ws.mkdir(parents=True, exist_ok=True)
    iso_db = isolated_ws / "bank.sqlite3"
    for suffix in ("-wal", "-shm", "-journal"):
        p = Path(str(iso_db) + suffix)
        if p.exists():
            p.unlink()
    src = sqlite3.connect(f"file:{src_db}?mode=ro", uri=True)
    dst = sqlite3.connect(str(iso_db))
    try:
        src.backup(dst)
        dst.execute("PRAGMA journal_mode=DELETE")
        dst.commit()
    finally:
        src.close()
        dst.close()
    (isolated_ws / "assets").mkdir(exist_ok=True)
    return iso_db


def sync_isolated_assets(source_ws: Path, isolated_ws: Path, asset_relpaths: set[str]) -> int:
    """Copy ONLY the referenced assets needed for modified questions into isolated_ws/assets."""
    src_assets = source_ws / "assets"
    dst_assets = isolated_ws / "assets"
    dst_assets.mkdir(parents=True, exist_ok=True)
    copied = 0
    for rel in sorted(asset_relpaths):
        name = Path(rel).name
        src_p = src_assets / name
        dst_p = dst_assets / name
        if src_p.is_file() and (not dst_p.is_file() or dst_p.stat().st_size != src_p.stat().st_size):
            shutil.copy2(src_p, dst_p)
            copied += 1
    return copied


def load_usable_records(db_path: Path) -> dict[int, dict[str, Any]]:
    conn = sqlite3.connect(f"file:{db_path}?mode=ro&immutable=1", uri=True)
    try:
        rows = conn.execute(
            """
            SELECT q.id, q.source_key, q.payload, rp.payload, sd.payload
            FROM questions q
            JOIN retrieval_profiles rp ON rp.id = q.source_key
            JOIN solution_drafts sd ON sd.id = q.source_key
            ORDER BY q.id
            """
        ).fetchall()
    finally:
        conn.close()

    out: dict[int, dict[str, Any]] = {}
    for qid, sk, qp, rp, sp in rows:
        rp_obj = decode_db_payload(rp)
        if not rp_obj or rp_obj.get("state") == "abstained":
            continue
        prof = rp_obj["profile"]
        if prof.get("status") == "abstained":
            continue
        q = decode_db_payload(qp)
        sp_obj = decode_db_payload(sp)
        if not sp_obj or not sp_obj.get("draft"):
            continue
        out[int(qid)] = {
            "qid": int(qid),
            "source_key": str(sk),
            "question": q,
            "stored_profile": rp_obj,
            "profile": prof,
            "stored_draft": sp_obj,
            "draft": sp_obj["draft"],
        }
    return out


def validate_entries_native_schema(entries: list[dict[str, Any]], tmp_dir: Path) -> dict[str, Any]:
    """Run native `retrieval validate --sidecar` in chunks and aggregate style_warnings."""
    tmp_dir.mkdir(parents=True, exist_ok=True)
    warn_counts: dict[str, int] = {}
    warns_by_sk: dict[str, list[dict[str, Any]]] = {}
    for idx in range(0, len(entries), 400):
        chunk = entries[idx : idx + 400]
        p = tmp_dir / f"_native_val_{os.getpid()}_{threading.get_ident()}_{idx}.json"
        write(p, {"format": "math-bank-retrieval", "version": 2, "entries": chunk})
        try:
            res = run_native_cli(["retrieval", "validate", "--sidecar", str(p)])
        finally:
            p.unlink(missing_ok=True)
        for k, v in (res.get("style_warning_counts") or {}).items():
            warn_counts[k] = warn_counts.get(k, 0) + int(v)
        for w in res.get("style_warnings") or []:
            sk = str(w.get("source_key") or "")
            warns_by_sk.setdefault(sk, []).append(w)
    return {
        "valid": True,
        "entries": len(entries),
        "style_warning_counts": warn_counts,
        "warns_by_sk": warns_by_sk,
    }


def strip_existing_svgs_to_tokens(html: str) -> tuple[str, list[str]]:
    """Replace embedded <svg>...</svg> with <!--KEEP_EXISTING_SVG:i--> tokens for compact prompts."""
    svgs: list[str] = []

    def _repl(match: re.Match[str]) -> str:
        idx = len(svgs)
        svgs.append(match.group(0))
        return f"<!--KEEP_EXISTING_SVG:{idx}-->"

    tokenized = ans_mod.SVG_BLOCK.sub(_repl, html or "")
    return tokenized, svgs


def restore_kept_svgs(html: str, original_svgs: list[str]) -> str:
    """Re-inject exact byte-identical original <svg> blocks for <!--KEEP_EXISTING_SVG:i-->."""

    def _repl(match: re.Match[str]) -> str:
        idx = int(match.group(1))
        if idx < 0 or idx >= len(original_svgs):
            raise ValueError(f"KEEP_EXISTING_SVG index {idx} out of range (0..{len(original_svgs) - 1})")
        return original_svgs[idx]

    return KEEP_SVG_RE.sub(_repl, html)


# ---------------------------------------------------------------------------
# Stage 0: init (0 AI)
# ---------------------------------------------------------------------------


def cmd_init(args: argparse.Namespace) -> int:
    work_dir = Path(args.work_dir).resolve()
    source_ws = Path(args.source_ws).resolve()
    iso_ws = work_dir / "isolated_ws"
    tmp_dir = work_dir / "tmp"
    work_dir.mkdir(parents=True, exist_ok=True)
    tmp_dir.mkdir(parents=True, exist_ok=True)

    iso_db = snapshot_workspace_db(source_ws, iso_ws)
    records = load_usable_records(iso_db)

    # Full-bank native Rust style check
    check_entries = []
    for rec in records.values():
        prof = dict(rec["profile"])
        prof["solution_draft"] = rec["draft"]
        check_entries.append(prof)
    native_res = validate_entries_native_schema(check_entries, tmp_dir)
    warns_by_sk = native_res["warns_by_sk"]

    tiers: dict[str, list[dict[str, Any]]] = {
        "tier0_mathml_only": [],
        "tier0_defect": [],
        "tier1_rich_candidate": [],
        "tier2_standard": [],
    }
    by_qid: dict[str, dict[str, Any]] = {}

    for qid, rec in sorted(records.items()):
        q = rec["question"]
        prof = rec["profile"]
        html = str(rec["draft"].get("html") or "")
        qtype = str(q.get("question_type") or "")
        domain = str(prof.get("domain") or "mixed")
        plain_stem = str(q.get("plain_text") or "")
        has_svg = bool(ans_mod.SVG_START.search(html))
        nw = [str(w.get("code") or w.get("kind") or w) for w in warns_by_sk.get(rec["source_key"], [])]
        sw = [
            w["code"]
            for w in ans_mod.audit_answer_soft_warnings(html, question_type=qtype, stem_text=plain_stem)
        ]
        plain_ans = ans_mod.TAG_STRIP.sub("", html)
        compact_stem = re.sub(r"\s+", "", plain_stem)
        broader_aux: list[str] = []
        if domain in ("geometry", "mixed") and not has_svg:
            for m in BROADER_AUX_RE.finditer(plain_ans):
                ph = re.sub(r"\s+", "", m.group(0))
                if ph and ph not in compact_stem:
                    broader_aux.append(m.group(0))
        mathml_fixable = ans_mod.normalize_answer_mathml(html) != html

        if nw or sw or broader_aux:
            tier = "tier0_defect"
        elif mathml_fixable:
            tier = "tier0_mathml_only"
        elif (
            qtype in ("解答题", "综合题")
            or (domain == "geometry" and len(plain_ans) >= 120)
            or (domain == "algebra" and len(plain_ans) >= 180)
        ):
            tier = "tier1_rich_candidate"
        else:
            tier = "tier2_standard"

        item = {
            "qid": qid,
            "source_key": rec["source_key"],
            "tier": tier,
            "domain": domain,
            "question_type": qtype,
            "chapter": str(q.get("chapter") or ""),
            "lesson": str(q.get("lesson") or ""),
            "has_svg": has_svg,
            "has_multi_method": "方法二" in html,
            "native_warnings": nw,
            "soft_warnings": sw,
            "broader_aux": broader_aux[:3],
            "mathml_fixable": mathml_fixable,
            "draft_chars": len(plain_ans),
            "asset_count": len(prof.get("asset_hashes") or {}),
        }
        tiers[tier].append(item)
        by_qid[str(qid)] = item

    summary = {
        "initialized_at": datetime.now().isoformat(timespec="seconds"),
        "source_workspace": str(source_ws),
        "isolated_workspace": str(iso_ws),
        "rules_sha256": digest(RULES_PATH),
        "usable_total": len(records),
        "native_style_warning_counts": native_res["style_warning_counts"],
        "tier_counts": {k: len(v) for k, v in tiers.items()},
    }
    write(work_dir / "triage.json", {"summary": summary, "tiers": tiers, "by_qid": by_qid})
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    return 0


# ---------------------------------------------------------------------------
# Stage 1: pack (0 AI)
# ---------------------------------------------------------------------------


def _build_audit_prompt(batch: dict[str, Any]) -> str:
    rules_text = RULES_PATH.read_text(encoding="utf-8").strip()
    img_note = (
        "本批已附上相关题目的真实题图 PNG（文件名格式 `q<题号>_<标签>.png`），几何题与图形辨析题必须逐图核对，严禁凭想象编造图形细节。"
        if batch["n_images"] > 0
        else "本批均为纯文字题，无题图附件。"
    )
    sample = json.dumps(
        {
            "batch_id": batch["batch_id"],
            "results": [
                {
                    "qid": 1001,
                    "source_key": "example:q1",
                    "action": "keep",
                    "reason": "已完全符合 V2 规范，单一最优解最简洁，无新增辅助线。",
                },
                {
                    "qid": 1002,
                    "source_key": "example:q2",
                    "action": "rewrite",
                    "reason": "原解析添加过点E作垂线辅助线但缺图，且存在难度相近的截长补短解法；已按规范重写并配独立槽位。",
                    "answer_html": (
                        '<div class="answer-solution">'
                        "<p>方法一：证明：过点 <math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mrow><mi>E</mi></mrow></math> 作 ...</p>"
                        '<div class="answer-figure"><!--TIKZ:q1002_m1--></div>'
                        "<p>方法二：证明：延长 ...</p>"
                        '<div class="answer-figure"><!--TIKZ:q1002_m2--></div>'
                        "</div>"
                    ),
                    "figure_specs": [
                        {
                            "stem": "q1002_m1",
                            "slot": "q1002_m1",
                            "qid": 1002,
                            "scope": "整题",
                            "kind": "auxiliary",
                            "role": "diagram",
                            "complexity": "standard",
                            "description": "保留原题图全部顶点与实线，新增虚线辅助线 EF⊥AB 于 F 并标直角符号与点名 F。",
                        }
                    ],
                },
            ],
        },
        ensure_ascii=False,
        indent=2,
    )
    return (
        f"你是严谨的初中数学教研编辑。请按最新版《数学题库 V2 标准答案编写规范》逐题审视附件 `questions.md` 中的**当前答案**，并决定保留（`keep`）或重写（`rewrite`）。\n"
        f"{img_note}\n\n"
        "【审阅与最小改动原则（非常重要）】\n"
        "1. 若当前答案已完全满足下方规范（数学完全正确、0 体例/MathML 违规、未遗漏辅助线配图、也无明显等价难度的更好第二解法），直接输出 `\"action\": \"keep\"` 及简短 `\"reason\"`，**不要重写**。\n"
        "2. 凡题目在 `questions.md` 中列出了 `native_warnings`（如 `rational_check`）或真实存在的 `soft_warnings`（如 `auxiliary_line_missing_figure`、`unverified_central_symmetry_claim`、`application_missing_final_answer`）或真实添加了辅助线却未配图，**必须 `rewrite`**。\n"
        "   - 若某条正则提示属于误报（例如题干本身早已给出该线段，解析并非新添辅助线），允许 `keep`，但必须同时写 `\"false_positive\": true` 并在 `reason` 中明确说明依据。\n"
        "3. **克制且等价难度的一题多解**：仅当某题/某小问确实存在**难度与步骤量相近、均符合初中课标教学价值**的不同解法时，按需补充 2 种、3 种（不限制只写 2 种）解法，用 `方法一：`、`方法二：`、`方法三：` 等清晰区分；严禁为普通计算、常规证明、常规选择/填空题硬凑绕远/超纲/换序伪多解。\n"
        "4. **几何辅助线必配图与已有 SVG 复用**：\n"
        "   - 当前答案中原有的嵌入 `<svg>` 已被脚本替换为 `<!--KEEP_EXISTING_SVG:0-->`（按顺序从 0 编号）。\n"
        "   - 若原图依然准确且无需改动，重写文字时直接原样保留 `<!--KEEP_EXISTING_SVG:0-->`（**不要**放进 `figure_specs`，也**严禁**手写 `<svg>`）。\n"
        "   - 凡需**新增**或**重绘**的作图/辅助线图（含选择/填空/解答题，以及多解法各自不同的辅助线），在对应位置放 `<!--TIKZ:<stem>-->`（如 `q277`、`q319_p1`、`q319_m1`、`q319_m2`、`q319_m3`），并在该题的 `figure_specs` 数组中提供完整规格：`qid`、`stem`、`slot`（须等于 `stem`）、`scope`（必须取该题 `scopes_hint` 中的原分问名，勿写 `方法一`）、`kind`（`construction|grid|coordinate|auxiliary`）、`role`（`diagram|grid|composite|flowchart`，其中 `composite` 必填 `panel_grid:{\"rows\":R,\"columns\":C}` 且 `R*C>=2`）、`complexity`（`simple|standard|complex`）、`description`（详细几何位置、原图实线与新增虚线辅助线、垂足/交点/对称点、直角标与全部字母标注）。\n"
        "5. 请严格只输出**单个 JSON 代码块**（不要在代码块外写额外解释），覆盖本批全部 `qid` 且顺序/身份完全一致：\n"
        f"```json\n{sample}\n```\n\n"
        "【最新版 V2 规范全文】\n"
        f"{rules_text}"
    )


def cmd_pack(args: argparse.Namespace) -> int:
    work_dir = Path(args.work_dir).resolve()
    triage_path = work_dir / "triage.json"
    if not triage_path.is_file():
        raise FileNotFoundError(f"Run `init` first; missing {triage_path}")
    triage = read(triage_path)
    source_ws = Path(triage["summary"]["source_workspace"])
    iso_ws = Path(triage["summary"]["isolated_workspace"])
    iso_db = iso_ws / "bank.sqlite3"
    tmp_dir = work_dir / "tmp"
    records = load_usable_records(iso_db)

    # Determine target QIDs
    auto_mathml_qids: list[int] = []
    audit_qids: list[int] = []
    if args.qids_file:
        raw_qids = Path(args.qids_file).read_text(encoding="utf-8")
        explicit = [int(x) for x in re.findall(r"\d+", raw_qids)]
        seen_e: set[int] = set()
        for qid in explicit:
            if qid in seen_e:
                continue
            seen_e.add(qid)
            if qid not in records:
                raise ValueError(f"Q{qid} from --qids-file not found among usable questions")
            audit_qids.append(qid)
    elif args.qids:
        explicit = [int(x.strip()) for x in args.qids.split(",") if x.strip()]
        for qid in explicit:
            if qid not in records:
                raise ValueError(f"Q{qid} not found among usable questions")
            audit_qids.append(qid)
    else:
        scope = args.scope
        if not args.skip_auto_mathml:
            auto_mathml_qids = [it["qid"] for it in triage["tiers"]["tier0_mathml_only"]]
        if scope == "tier0":
            audit_qids = [it["qid"] for it in triage["tiers"]["tier0_defect"]]
        elif scope == "tier1":
            audit_qids = [it["qid"] for it in triage["tiers"]["tier1_rich_candidate"]]
        elif scope == "tier0+1":
            audit_qids = [it["qid"] for it in triage["tiers"]["tier0_defect"]] + [
                it["qid"] for it in triage["tiers"]["tier1_rich_candidate"]
            ]
        elif scope == "all":
            audit_qids = (
                [it["qid"] for it in triage["tiers"]["tier0_defect"]]
                + [it["qid"] for it in triage["tiers"]["tier1_rich_candidate"]]
                + [it["qid"] for it in triage["tiers"]["tier2_standard"]]
            )
        else:
            raise ValueError(f"Unsupported --scope: {scope}")
        if args.offset and args.offset > 0:
            audit_qids = audit_qids[args.offset :]
        if args.limit and args.limit > 0:
            audit_qids = audit_qids[: args.limit]

    # 1. Deterministic MathML-only auto-fix (0 AI!)
    auto_fixed: list[dict[str, Any]] = []
    for qid in auto_mathml_qids:
        rec = records[qid]
        old_html = str(rec["draft"].get("html") or "")
        new_html = ans_mod.normalize_answer_mathml(old_html)
        if new_html != old_html:
            auto_fixed.append(
                {
                    "qid": qid,
                    "source_key": rec["source_key"],
                    "reason": "deterministic_mathml_normalize",
                    "answer_html": new_html,
                }
            )
    write(work_dir / "auto_fixed.json", {"count": len(auto_fixed), "items": auto_fixed})

    # 2. Render source question images to shared immutable <asset_sha256>.png cache on F-drive
    src_assets_dir = source_ws / "assets"
    png_cache_dir = work_dir / "source_pngs"
    asset_paths_to_render: list[Path] = []
    sha_by_path: dict[str, str] = {}
    ordered_assets_by_qid: dict[int, list[tuple[str, str]]] = {}
    for qid in audit_qids:
        rec = records[qid]
        q = rec["question"]
        ah = rec["profile"].get("asset_hashes") or {}
        ordered = extract_ordered_page_assets(q.get("pages") or [], ah)
        ordered_assets_by_qid[qid] = ordered
        for rel, _lbl in ordered:
            p = src_assets_dir / Path(rel).name
            if p.is_file():
                rp = p.resolve()
                asset_paths_to_render.append(rp)
                if rel in ah and ah[rel]:
                    sha_by_path[str(rp)] = str(ah[rel])
    rendered_png_map = render_approved_assets_to_png(
        asset_paths_to_render,
        png_cache_dir,
        tmp_dir=tmp_dir,
        asset_sha_by_path=sha_by_path,
    )

    # 3. Prepare per-question items and group into batches (separate figure vs pure-text for dense packing)
    existing_svg_dir = work_dir / "existing_svgs"
    existing_svg_dir.mkdir(parents=True, exist_ok=True)

    fig_items: list[dict[str, Any]] = []
    text_items: list[dict[str, Any]] = []
    for qid in audit_qids:
        rec = records[qid]
        q = rec["question"]
        prof = rec["profile"]
        t_item = triage["by_qid"][str(qid)]
        old_html = str(rec["draft"].get("html") or "")
        tokenized_html, orig_svgs = strip_existing_svgs_to_tokens(old_html)
        svg_files: list[str] = []
        for s_idx, svg_raw in enumerate(orig_svgs):
            sp = existing_svg_dir / f"q{qid}_{s_idx}.svg"
            sp.write_text(svg_raw, encoding="utf-8")
            svg_files.append(str(sp))

        scopes_hint = native_original_scopes(q)
        pages_html = "\n".join(str(pg.get("html") or "") for pg in (q.get("pages") or []))
        readable_stem = html_to_readable(pages_html or str(q.get("stem_html") or ""))
        imgs: list[dict[str, str]] = []
        for rel, lbl in ordered_assets_by_qid[qid]:
            src_p = (src_assets_dir / Path(rel).name).resolve()
            png_p = rendered_png_map.get(str(src_p))
            if png_p and png_p.is_file():
                imgs.append({"rel": rel, "label": lbl, "png_path": str(png_p.resolve())})

        packed_q = {
            "qid": qid,
            "source_key": rec["source_key"],
            "tier": t_item["tier"],
            "domain": str(prof.get("domain") or "mixed"),
            "question_type": str(q.get("question_type") or ""),
            "chapter": str(q.get("chapter") or ""),
            "lesson": str(q.get("lesson") or ""),
            "scopes_hint": scopes_hint,
            "plain_text": str(q.get("plain_text") or ""),
            "readable_stem": readable_stem,
            "tokenized_answer_html": tokenized_html,
            "existing_svg_files": svg_files,
            "native_warnings": t_item["native_warnings"],
            "soft_warnings": t_item["soft_warnings"],
            "broader_aux": t_item["broader_aux"],
            "source_images": imgs,
        }
        if imgs:
            fig_items.append(packed_q)
        else:
            text_items.append(packed_q)

    def _chunk_items(items: list[dict[str, Any]], max_q: int, max_imgs: int) -> list[list[dict[str, Any]]]:
        groups: list[list[dict[str, Any]]] = []
        cur: list[dict[str, Any]] = []
        cur_imgs = 0
        for it in items:
            n_img = len(it["source_images"])
            if cur and (len(cur) >= max_q or cur_imgs + n_img > max_imgs):
                groups.append(cur)
                cur = []
                cur_imgs = 0
            cur.append(it)
            cur_imgs += n_img
        if cur:
            groups.append(cur)
        return groups

    # Respect Gemini's 10-attachment ceiling: 1 questions.md + <= max_images PNGs (default 8)
    max_imgs = min(int(args.max_images), 9)
    groups = _chunk_items(fig_items, int(args.batch_size), max_imgs) + _chunk_items(
        text_items, int(args.text_batch_size), 0
    )

    batches_dir = work_dir / "batches"
    if batches_dir.exists():
        shutil.rmtree(batches_dir)
    batches_dir.mkdir(parents=True, exist_ok=True)

    manifest: list[dict[str, Any]] = []
    for idx, grp in enumerate(groups, 1):
        bid = f"b{idx:03d}"
        bdir = batches_dir / bid
        att_dir = bdir / "attachments"
        att_dir.mkdir(parents=True, exist_ok=True)

        upload_images: list[dict[str, str]] = []
        img_labels_by_qid: dict[int, list[str]] = {}
        for it in grp:
            labels = []
            for i_idx, im in enumerate(it["source_images"], 1):
                safe_lbl = re.sub(r"[^A-Za-z0-9_-]+", "_", im["label"]).strip("_") or f"fig{i_idx}"
                fname = f"q{it['qid']}_{safe_lbl}.png"
                dst_p = att_dir / fname
                if dst_p.exists():
                    fname = f"q{it['qid']}_{safe_lbl}_{i_idx}.png"
                    dst_p = att_dir / fname
                shutil.copy2(im["png_path"], dst_p)
                upload_images.append({"path": str(dst_p.resolve()), "sha256": digest(dst_p)})
                labels.append(f"{im['label']}→`{fname}`")
            img_labels_by_qid[it["qid"]] = labels

        md_lines = [f"# 存量答案审阅与重写批次 {bid}（共 {len(grp)} 题）", ""]
        for it in grp:
            warn_parts = []
            if it["native_warnings"]:
                warn_parts.append(f"native_warnings={it['native_warnings']}")
            if it["soft_warnings"]:
                warn_parts.append(f"soft_warnings={it['soft_warnings']}")
            if it["broader_aux"]:
                warn_parts.append(f"broader_aux_no_svg={it['broader_aux']}")
            warn_str = "；".join(warn_parts) if warn_parts else "无自动告警（常规质量/多解/辅助线配图复审）"
            img_str = "；".join(img_labels_by_qid[it["qid"]]) if img_labels_by_qid[it["qid"]] else "无"
            md_lines.extend(
                [
                    f"## Q{it['qid']} | {it['question_type']} | domain={it['domain']} | {it['source_key']}",
                    f"- 章节：{it['chapter']} / {it['lesson']} | scopes_hint：`{json.dumps(it['scopes_hint'], ensure_ascii=False)}` | 原答案已有SVG数：`{len(it['existing_svg_files'])}`",
                    f"- 自动预检提示：{warn_str}",
                    f"- 题图附件：{img_str}",
                    f"- 题干内容：\n{it['readable_stem']}",
                    f"- 当前答案 HTML（已有 `<svg>` 已用 `<!--KEEP_EXISTING_SVG:i-->` 占位）：\n```html\n{it['tokenized_answer_html']}\n```",
                    "",
                ]
            )
        qmd_path = bdir / "questions.md"
        qmd_path.write_text("\n".join(md_lines), encoding="utf-8")
        upload_files = [{"path": str(qmd_path.resolve()), "sha256": digest(qmd_path)}, *upload_images]

        batch_obj = {
            "batch_id": bid,
            "count": len(grp),
            "n_images": len(upload_images),
            "qids": [it["qid"] for it in grp],
            "questions": grp,
            "upload_files": upload_files,
            "rules_sha256": digest(RULES_PATH),
        }
        write(bdir / "batch.json", batch_obj)
        manifest.append(
            {
                "batch_id": bid,
                "count": len(grp),
                "n_images": len(upload_images),
                "qids": batch_obj["qids"],
                "batch_path": str((bdir / "batch.json").resolve()),
            }
        )

    pack_summary = {
        "packed_at": datetime.now().isoformat(timespec="seconds"),
        "scope": str(Path(args.qids_file).resolve()) if args.qids_file else (args.qids if args.qids else args.scope),
        "auto_mathml_fixed_count": len(auto_fixed),
        "audit_questions_count": len(audit_qids),
        "batches_count": len(manifest),
        "figure_batches": sum(1 for m in manifest if m["n_images"] > 0),
        "text_batches": sum(1 for m in manifest if m["n_images"] == 0),
    }
    write(batches_dir / "manifest.json", {"summary": pack_summary, "batches": manifest})
    print(json.dumps(pack_summary, ensure_ascii=False, indent=2))
    return 0


# ---------------------------------------------------------------------------
# Stage 2: run-audit (Gemini Web via WebGeminiTransport + strict inline QA)
# ---------------------------------------------------------------------------


def _validate_audit_reply(
    batch: dict[str, Any],
    parsed: dict[str, Any],
    records: dict[int, dict[str, Any]],
    tmp_dir: Path,
) -> None:
    if not isinstance(parsed, dict) or not isinstance(parsed.get("results"), list):
        raise ValueError("JSON 必须包含顶层数组字段 results")
    expected = {int(q["qid"]): q for q in batch["questions"]}
    rows = parsed["results"]
    by_qid: dict[int, dict[str, Any]] = {}
    for r in rows:
        if not isinstance(r, dict) or "qid" not in r:
            raise ValueError("results 中每项必须为包含 qid 的对象")
        qid = int(r["qid"])
        if qid in by_qid:
            raise ValueError(f"重复的 qid={qid}")
        by_qid[qid] = r
    if by_qid.keys() != expected.keys():
        missing = sorted(expected.keys() - by_qid.keys())
        extra = sorted(by_qid.keys() - expected.keys())
        raise ValueError(f"qid 不匹配: missing={missing}, extra={extra}")

    # Merge any top-level figure_specs[] (Section 4 format) into matching per-item figure_specs
    top_specs_by_qid: dict[int, list[dict[str, Any]]] = {}
    for sp in parsed.get("figure_specs") or []:
        if isinstance(sp, dict) and "qid" in sp:
            top_specs_by_qid.setdefault(int(sp["qid"]), []).append(sp)

    native_check_entries: list[dict[str, Any]] = []
    for qid, q in expected.items():
        r = by_qid[qid]
        if str(r.get("source_key") or "") != q["source_key"]:
            raise ValueError(f"Q{qid} source_key 不匹配")
        action = str(r.get("action") or "").strip().lower()
        if action not in ("keep", "rewrite"):
            raise ValueError(f"Q{qid} action 必须为 keep 或 rewrite，收到 {action!r}")

        if action == "keep":
            if q["native_warnings"]:
                raise ValueError(f"Q{qid} 存在原生硬告警 {q['native_warnings']}，禁止 keep，必须 rewrite")
            if q["soft_warnings"] and not r.get("false_positive"):
                raise ValueError(
                    f"Q{qid} 存在规则告警 {q['soft_warnings']}，禁止直接 keep（若确为误报须显式给 false_positive:true 与理由）"
                )
            continue

        raw_html = str(r.get("answer_html") or "").strip()
        if not raw_html:
            raise ValueError(f"Q{qid} rewrite 时 answer_html 不能为空")
        if ans_mod.SVG_START.search(raw_html):
            raise ValueError(f"Q{qid} 严禁手写 <svg>，已有图请用 <!--KEEP_EXISTING_SVG:i-->，新图请用 <!--TIKZ:stem-->")

        # Normalize MathML deterministically in-place!
        norm_html = ans_mod.normalize_answer_mathml(raw_html)
        r["answer_html"] = norm_html

        # Verify KEEP_EXISTING_SVG indices
        n_orig = len(q["existing_svg_files"])
        for m in KEEP_SVG_RE.finditer(norm_html):
            idx = int(m.group(1))
            if idx < 0 or idx >= n_orig:
                raise ValueError(f"Q{qid} 引用了不存在的 KEEP_EXISTING_SVG:{idx}（原答案仅有 {n_orig} 幅图）")

        # Validate TIKZ placeholders & figure_specs 1:1
        placeholders = [m.group(1).strip() for m in ans_mod.MARK.finditer(norm_html)]
        if len(placeholders) != len(set(placeholders)):
            raise ValueError(f"Q{qid} 存在重复 TIKZ 占位符: {placeholders}")
        item_specs = r.get("figure_specs") or []
        if not isinstance(item_specs, list):
            raise ValueError(f"Q{qid} figure_specs 必须为数组")
        merged_specs: list[dict[str, Any]] = []
        seen_raw_stems: set[str] = set()
        for sp in [*item_specs, *top_specs_by_qid.get(qid, [])]:
            st = str(sp.get("stem") or "").strip()
            if st and st in seen_raw_stems:
                continue
            if st:
                seen_raw_stems.add(st)
            merged_specs.append(sp)
        allowed_scopes = set(q["scopes_hint"])
        norm_specs = [ans_mod._strict_normalize_spec(sp, qid, allowed_scopes) for sp in merged_specs]
        stems = [sp["stem"] for sp in norm_specs]
        if len(stems) != len(set(stems)):
            raise ValueError(f"Q{qid} figure_specs 存在重复 stem: {stems}")
        if set(placeholders) != set(stems):
            raise ValueError(f"Q{qid} TIKZ 占位符 {placeholders} 与 figure_specs stems {stems} 必须严格一一对应")
        r["figure_specs"] = norm_specs

        # Soft warnings check (treat KEEP_EXISTING_SVG as a valid figure)
        soft_check_html = KEEP_SVG_RE.sub(lambda m: f"<!--TIKZ:existing_{m.group(1)}-->", norm_html)
        sw = ans_mod.audit_answer_soft_warnings(
            soft_check_html,
            question_type=q["question_type"],
            stem_text=q["plain_text"],
        )
        if sw:
            raise ValueError(f"Q{qid} 仍触发软体例告警: {[w['code'] + ':' + w['message'] for w in sw]}")

        # Prepare entry for native Rust retrieval validate (replace placeholders with minimal valid SVG)
        rust_check_html = ans_mod.MARK.sub(DUMMY_SVG, soft_check_html)
        rec = records[qid]
        prof = dict(rec["profile"])
        prof["profile_revision"] = int(prof["profile_revision"]) + 1
        prof["solution_draft"] = {
            "html": rust_check_html,
            "origin": rec["draft"].get("origin") or "no_reference_solve",
            "verification": rec["draft"].get("verification") or "self_checked",
        }
        native_check_entries.append(prof)

    if native_check_entries:
        val_res = validate_entries_native_schema(native_check_entries, tmp_dir)
        if val_res["style_warning_counts"]:
            details = []
            for sk, wlist in val_res["warns_by_sk"].items():
                details.append(f"{sk}: {wlist[:3]}")
            raise ValueError(f"原生 Rust 校验未达 0 告警: {val_res['style_warning_counts']} | {'; '.join(details[:4])}")


def cmd_run_audit(args: argparse.Namespace) -> int:
    work_dir = Path(args.work_dir).resolve()
    manifest_path = work_dir / "batches/manifest.json"
    if not manifest_path.is_file():
        raise FileNotFoundError(f"Run `pack` first; missing {manifest_path}")
    triage = read(work_dir / "triage.json")
    iso_db = Path(triage["summary"]["isolated_workspace"]) / "bank.sqlite3"
    records = load_usable_records(iso_db)
    tmp_dir = work_dir / "tmp"
    manifest = read(manifest_path)["batches"]

    wanted_ids = set(x.strip() for x in args.batch_ids.split(",") if x.strip()) if args.batch_ids else None
    jobs: list[TransportJob] = []
    batch_by_id: dict[str, dict[str, Any]] = {}
    for entry in manifest:
        bid = entry["batch_id"]
        if wanted_ids is not None and bid not in wanted_ids:
            continue
        batch = read(Path(entry["batch_path"]))
        batch_by_id[bid] = batch
        prompt = _build_audit_prompt(batch)
        input_sha = canonical_sha256(
            {
                "stage": "audit",
                "batch_id": bid,
                "model": args.model,
                "prompt": prompt,
                "files": [f["sha256"] for f in batch["upload_files"]],
            }
        )
        jobs.append(
            TransportJob(
                job_id=bid,
                stage="audit",
                input_sha256=input_sha,
                model=args.model,
                prompt=prompt,
                files=batch["upload_files"],
            )
        )

    jobs_root = work_dir / "web_jobs"
    allowed_roots = [work_dir]
    if args.replay_dir:
        transport = ReplayTransport(Path(args.replay_dir))
        results = {}
        for job in jobs:
            jdir = jobs_root / job.stage / job.job_id
            jdir.mkdir(parents=True, exist_ok=True)
            parsed = transport.execute_job(job, job_dir=jdir, allowed_roots=allowed_roots)
            _validate_audit_reply(batch_by_id[job.job_id], parsed, records, tmp_dir)
            write(
                jdir / "completed.json",
                {
                    "job_id": job.job_id,
                    "stage": job.stage,
                    "input_sha256": job.input_sha256,
                    "model": job.model,
                    "parsed": parsed,
                },
            )
            results[job.job_id] = parsed
    else:
        concurrency = _parse_concurrency(args.concurrency)
        transport = WebGeminiTransport(wait_seconds=int(args.wait_seconds), workers=concurrency)
        results = {}
        audit_errors: list[dict[str, Any]] = []

        def _validate_cb(j: TransportJob, parsed: dict[str, Any]) -> None:
            _validate_audit_reply(batch_by_id[j.job_id], parsed, records, tmp_dir)

        if args.continue_on_error:
            # Resolve already-completed batches first so we never launch MCP if everything is cached.
            pending_jobs: list[TransportJob] = []
            for job in jobs:
                done_path = jobs_root / job.stage / job.job_id / "completed.json"
                if done_path.is_file():
                    saved = read(done_path)
                    if saved.get("input_sha256") == job.input_sha256 and isinstance(saved.get("parsed"), dict):
                        try:
                            _validate_cb(job, saved["parsed"])
                            results[job.job_id] = saved["parsed"]
                            continue
                        except Exception:
                            pass
                pending_jobs.append(job)

            if pending_jobs:
                blocked_exc: TransportBlockedError | None = None
                try:
                    with transport.session(jobs_root=jobs_root, models=[args.model]):
                        def _run_one_batch(job: TransportJob) -> tuple[str, dict[str, Any]]:
                            part = transport.run_jobs(
                                [job],
                                jobs_root=jobs_root,
                                allowed_roots=allowed_roots,
                                validate_parsed=_validate_cb,
                                max_attempts=int(args.max_attempts),
                            )
                            return job.job_id, part[job.job_id]

                        if concurrency == 1 or len(pending_jobs) == 1:
                            for job in pending_jobs:
                                try:
                                    jid, parsed = _run_one_batch(job)
                                    results[jid] = parsed
                                except TransportBlockedError as exc:
                                    blocked_exc = exc
                                    break
                                except Exception as exc:
                                    print(f"BATCH_ERROR {job.job_id}: {exc}", file=sys.stderr, flush=True)
                                    audit_errors.append({"batch_id": job.job_id, "error": str(exc)})
                        else:
                            with ThreadPoolExecutor(max_workers=min(concurrency, len(pending_jobs))) as pool:
                                fut_map = {pool.submit(_run_one_batch, job): job for job in pending_jobs}
                                for fut in as_completed(fut_map):
                                    job = fut_map[fut]
                                    try:
                                        jid, parsed = fut.result()
                                        results[jid] = parsed
                                    except TransportBlockedError as exc:
                                        blocked_exc = exc
                                        for pending_fut in fut_map:
                                            pending_fut.cancel()
                                    except Exception as exc:
                                        print(f"BATCH_ERROR {job.job_id}: {exc}", file=sys.stderr, flush=True)
                                        audit_errors.append({"batch_id": job.job_id, "error": str(exc)})
                except TransportBlockedError as exc:
                    blocked_exc = exc
                write(work_dir / "audit_errors.json", {"count": len(audit_errors), "errors": audit_errors})
                if blocked_exc is not None:
                    print(f"BLOCKED HARD STOP: {blocked_exc}", file=sys.stderr)
                    return blocked_exc.exit_code
            else:
                write(work_dir / "audit_errors.json", {"count": 0, "errors": []})
        else:
            try:
                results = transport.run_jobs(
                    jobs,
                    jobs_root=jobs_root,
                    allowed_roots=allowed_roots,
                    validate_parsed=_validate_cb,
                    max_attempts=int(args.max_attempts),
                )
            except TransportBlockedError as exc:
                print(f"BLOCKED HARD STOP: {exc}", file=sys.stderr)
                return exc.exit_code

    keeps = 0
    rewrites = 0
    new_figs = 0
    multi_method_rewrites = 0
    for parsed in results.values():
        for r in parsed.get("results") or []:
            if r.get("action") == "keep":
                keeps += 1
            else:
                rewrites += 1
                new_figs += len(r.get("figure_specs") or [])
                if "方法二" in str(r.get("answer_html") or ""):
                    multi_method_rewrites += 1

    total_reviewed = keeps + rewrites
    print(
        json.dumps(
            {
                "batches_completed": len(results),
                "total_reviewed": total_reviewed,
                "keep_count": keeps,
                "rewrite_count": rewrites,
                "multi_method_rewrites": multi_method_rewrites,
                "keep_rate": round(keeps / total_reviewed, 4) if total_reviewed else 0.0,
                "multi_method_rate": round(multi_method_rewrites / total_reviewed, 4) if total_reviewed else 0.0,
                "new_figure_specs_count": new_figs,
            },
            ensure_ascii=False,
            indent=2,
        )
    )
    return 0


# ---------------------------------------------------------------------------
# Stage 3: draw-figures (Gemini Web TikZ + local XeLaTeX/dvisvgm + Gemini Visual Judge)
# ---------------------------------------------------------------------------


def _build_tikz_draw_prompt(
    spec: dict[str, Any],
    q: dict[str, Any],
    answer_html: str,
    *,
    has_source_img: bool,
    prev_tex: str = "",
    error_feedback: str = "",
) -> str:
    skill_text = TIKZ_SKILL_PATH.read_text(encoding="utf-8").strip()
    src_note = (
        "已附上该题的真实原题图 PNG：必须忠实保持原题图的几何朝向、比例、顶点字母与实线主轮廓，仅在此基础上用虚线（`densely dashed, line width=0.85pt`）清晰绘出解析中新添加的辅助线、垂足/交点/对称点、直角标和新增字母。"
        if has_source_img
        else "本题无原题图，请严格依据题干、解析与规格说明构造精确的平面几何/坐标/网格解答配图。"
    )
    retry_block = ""
    if error_feedback:
        retry_block = (
            "\n\n【上轮编译或视觉审校反馈（务必逐项修正）】\n"
            f"{error_feedback}\n"
            + (f"\n上轮 `.tex` 源码供定向修改：\n```tex\n{prev_tex}\n```" if prev_tex else "")
        )
    return (
        f"你是初中数学出版级 LaTeX/TikZ 绘图专家。请为 Q{spec['qid']} 的解答插图槽位 `{spec['stem']}` 生成可直接经 XeLaTeX 编译的**完整独立 `.tex` 文档**。\n"
        f"{src_note}\n\n"
        f"【题目与解析上下文】\n"
        f"- 题型：{q['question_type']} | 所属分问：{spec['scope']}\n"
        f"- 题干：\n{q['readable_stem']}\n"
        f"- 对应解析 HTML：\n{answer_html}\n\n"
        f"【插图规格 `figure_spec`】\n```json\n{json.dumps(spec, ensure_ascii=False, indent=2)}\n```\n"
        f"{retry_block}\n\n"
        "【解答辅助线配色与线型补充】\n"
        "- 原题主图形线条使用纯黑实线 `line width=1.15pt, line cap=round, line join=round`；\n"
        "- 解析新添加的辅助线、作图弧、延长线、高/垂线、对称连线使用 `densely dashed, line width=0.85pt`（保持教材黑白风格，不要擅自使用花哨彩色）；\n"
        "- 所有顶点、交点、垂足与直角符号清晰避让，严禁文字压线或重叠。\n\n"
        "【输出格式】\n"
        "请只输出**单个 `tex` 代码块**（包含完整的 `\\documentclass[tikz,border=4pt]{standalone}` ... `\\end{document}`，不要用 JSON 包裹，避免反斜杠转义出错）：\n"
        "```tex\n\\documentclass[tikz,border=4pt]{standalone}\n...\n\\end{document}\n```\n\n"
        "【LaTeX/TikZ 绘图规范全文】\n"
        f"{skill_text}"
    )


def _open_rgb_on_white(path: Path):
    from PIL import Image

    with Image.open(path) as im:
        if im.mode in ("RGBA", "LA") or (im.mode == "P" and "transparency" in im.info):
            rgba = im.convert("RGBA")
            white = Image.new("RGB", rgba.size, "white")
            white.paste(rgba, mask=rgba.getchannel("A"))
            return white
        return im.convert("RGB")


def _compose_compare_png(source_pngs: list[Path], proof_png: Path, out_png: Path, stem: str) -> Path:
    from PIL import Image, ImageDraw

    proof_im = _open_rgb_on_white(proof_png)
    target_h = max(480, min(900, proof_im.height))
    scale_p = target_h / max(1, proof_im.height)
    proof_resized = proof_im.resize((max(1, int(proof_im.width * scale_p)), target_h), Image.Resampling.LANCZOS)

    panels: list[tuple[str, Image.Image]] = []
    if source_pngs:
        src_ims = [_open_rgb_on_white(p) for p in source_pngs[:4] if p.is_file()]
        if src_ims:
            # Stack or single source figure scaled to target_h
            max_w = max(im.width for im in src_ims)
            total_h = sum(im.height for im in src_ims) + 12 * (len(src_ims) - 1)
            canvas_src = Image.new("RGB", (max_w, total_h), "white")
            y = 0
            for im in src_ims:
                canvas_src.paste(im, ((max_w - im.width) // 2, y))
                y += im.height + 12
            scale_s = target_h / max(1, canvas_src.height)
            src_resized = canvas_src.resize(
                (max(1, int(canvas_src.width * scale_s)), target_h), Image.Resampling.LANCZOS
            )
            panels.append(("SOURCE QUESTION FIGURE", src_resized))

    panels.append((f"ANSWER FIGURE PROOF ({stem})", proof_resized))

    pad = 24
    banner_h = 34
    total_w = sum(im.width for _, im in panels) + pad * (len(panels) + 1)
    total_h = target_h + banner_h + pad * 2
    out = Image.new("RGB", (total_w, total_h), (246, 248, 247))
    draw = ImageDraw.Draw(out)
    x = pad
    for title, im in panels:
        draw.text((x, pad + 6), title, fill=(25, 45, 35))
        draw.rectangle([x - 1, pad + banner_h - 1, x + im.width, pad + banner_h + im.height], outline=(190, 200, 195))
        out.paste(im, (x, pad + banner_h))
        x += im.width + pad

    out_png.parent.mkdir(parents=True, exist_ok=True)
    out.save(out_png, "PNG")
    return out_png


def _build_judge_prompt(spec: dict[str, Any], q: dict[str, Any], answer_html: str) -> str:
    return (
        f"你是初中数学出版图视觉审校员。请仔细对照所附对比图（左：原题图（若有）；右：解答配图 `{spec['stem']}` 300dpi 实渲染），独立核验解答配图是否达到出版标准。\n\n"
        f"- 题目：{q['readable_stem']}\n"
        f"- 解答 HTML：{answer_html}\n"
        f"- 插图规格：{json.dumps(spec, ensure_ascii=False)}\n\n"
        "【核验项】\n"
        "1. 几何拓扑与朝向是否忠实原题图，无镜面翻转、顶点错位或擅自特殊化。\n"
        "2. 解析中新增的辅助线是否全部用虚线清晰绘出，垂足/交点/对称点/直角标与解析文字一致。\n"
        "3. 所有字母、数字、符号是否清晰可读，无压线、无文字重叠、无裁切溢出。\n\n"
        "请只输出单个 JSON 代码块：\n"
        '```json\n{"verdict": "PASS", "score": 96, "issues": [], "fix_instructions": ""}\n```\n'
        "`verdict` 仅允许 `PASS`（可直接出版）、`MINOR_FIXABLE`（基本可用但有小瑕疵可微调）、`FAIL`（几何错误/缺线/错标/严重重叠，必须重画）。"
    )


def _extract_tex_from_reply(text_or_parsed: Any, tc_mod: Any) -> str:
    if isinstance(text_or_parsed, dict):
        if isinstance(text_or_parsed.get("tex"), str):
            return tc_mod.extract_tex(text_or_parsed["tex"])
        if isinstance(text_or_parsed.get("text"), str):
            return tc_mod.extract_tex(text_or_parsed["text"])
    if isinstance(text_or_parsed, str):
        return tc_mod.extract_tex(text_or_parsed)
    raise ValueError("Unable to extract standalone LaTeX .tex document from model reply")


def _verdict_rank(v: str) -> int:
    return {"PASS": 3, "MINOR_FIXABLE": 2, "FAIL": 1}.get(str(v).upper(), 0)


def _write_figure_gallery(fig_root: Path, finals: list[dict[str, Any]]) -> None:
    cards = []
    for item in finals:
        cmp_rel = os.path.relpath(item["compare_png"], fig_root).replace("\\", "/")
        cards.append(
            f'<div class="card"><h3>{html_escape(item["stem"])} (Q{item["qid"]}) — '
            f'<span class="v-{html_escape(item["verdict"])}">{html_escape(item["verdict"])} ({item["score"]})</span></h3>'
            f'<p>{html_escape(item.get("description") or "")}</p>'
            f'<img src="{html_escape(cmp_rel)}" alt="{html_escape(item["stem"])}"/></div>'
        )
    html = (
        "<!doctype html><meta charset='utf-8'><title>Answer Figures Visual Review</title>"
        "<style>body{font-family:system-ui,sans-serif;background:#f4f6f5;padding:20px}"
        ".card{background:#fff;border:1px solid #d7e0dc;border-radius:10px;padding:14px;margin-bottom:16px}"
        ".card img{max-width:100%;height:auto;border:1px solid #e3e8e5}"
        ".v-PASS{color:#157347}.v-MINOR_FIXABLE{color:#b06d00}.v-FAIL{color:#b02a37}</style>"
        f"<h1>Answer Figures Gallery ({len(finals)})</h1>{''.join(cards)}"
    )
    (fig_root / "review_gallery.html").write_text(html, encoding="utf-8")


def cmd_draw_figures(args: argparse.Namespace) -> int:
    work_dir = Path(args.work_dir).resolve()
    manifest = read(work_dir / "batches/manifest.json")["batches"]
    jobs_root = work_dir / "web_jobs"
    fig_root = work_dir / "figures"
    fig_root.mkdir(parents=True, exist_ok=True)
    tmp_dir = work_dir / "tmp"
    tmp_dir.mkdir(parents=True, exist_ok=True)

    embed_mod = _load_embed_module()
    tc_mod = _load_tikz_compiler()

    # Collect all emitted figure_specs from completed audit batches
    tasks: list[dict[str, Any]] = []
    for entry in manifest:
        bid = entry["batch_id"]
        done_path = jobs_root / "audit" / bid / "completed.json"
        if not done_path.is_file():
            continue
        batch = read(Path(entry["batch_path"]))
        q_by_id = {int(q["qid"]): q for q in batch["questions"]}
        parsed = read(done_path)["parsed"]
        for r in parsed.get("results") or []:
            if r.get("action") != "rewrite":
                continue
            qid = int(r["qid"])
            q = q_by_id[qid]
            for spec in r.get("figure_specs") or []:
                tasks.append(
                    {
                        "stem": spec["stem"],
                        "qid": qid,
                        "spec": spec,
                        "question": q,
                        "answer_html": r["answer_html"],
                    }
                )

    write(fig_root / "manifest.json", {"count": len(tasks), "stems": [t["stem"] for t in tasks]})
    if not tasks:
        print(json.dumps({"figures_total": 0, "pass": 0, "minor": 0, "fail": 0}, ensure_ascii=False, indent=2))
        return 0

    wanted_stems = set(x.strip() for x in args.stems.split(",") if x.strip()) if args.stems else None
    concurrency = _parse_concurrency(args.concurrency)
    transport = (
        ReplayTransport(Path(args.replay_dir))
        if args.replay_dir
        else WebGeminiTransport(wait_seconds=int(args.wait_seconds), workers=concurrency)
    )

    selected_tasks = [t for t in tasks if wanted_stems is None or t["stem"] in wanted_stems]
    finals_by_stem: dict[str, dict[str, Any]] = {}
    pending_tasks: list[dict[str, Any]] = []
    for task in selected_tasks:
        stem = task["stem"]
        spec = task["spec"]
        ans_html = task["answer_html"]
        item_dir = fig_root / "items" / stem
        item_dir.mkdir(parents=True, exist_ok=True)
        final_path = item_dir / "final.json"
        spec_sha = canonical_sha256({"spec": spec, "answer_html": ans_html})
        if final_path.is_file() and not args.force:
            saved = read(final_path)
            if saved.get("spec_sha256") == spec_sha and Path(saved["flat_svg"]).is_file():
                finals_by_stem[stem] = saved
                continue
        pending_tasks.append({**task, "item_dir": item_dir, "final_path": final_path, "spec_sha": spec_sha})

    draw_allowed_roots = [work_dir, resolve_global_png_cache_dir(work_dir / "source_pngs")]

    def _process_single_figure(task: dict[str, Any]) -> tuple[dict[str, Any] | None, dict[str, Any] | None]:
        stem = task["stem"]
        spec = task["spec"]
        q = task["question"]
        ans_html = task["answer_html"]
        item_dir: Path = task["item_dir"]
        final_path: Path = task["final_path"]
        spec_sha: str = task["spec_sha"]

        src_pngs = [Path(im["png_path"]) for im in q.get("source_images") or [] if Path(im["png_path"]).is_file()]
        candidates: list[dict[str, Any]] = []
        prev_tex = ""
        feedback = ""
        last_compare_png: Path | None = None

        for rnd in range(1, int(args.max_rounds) + 1):
            rdir = item_dir / f"round_{rnd}"
            rdir.mkdir(parents=True, exist_ok=True)
            # Attach source PNG on round 1 (or compare PNG on visual repair round; 0 files on compile error)
            draw_files: list[dict[str, str]] = []
            if rnd == 1 and src_pngs:
                for p in src_pngs[:4]:
                    draw_files.append({"path": str(p.resolve()), "sha256": digest(p)})
            elif last_compare_png is not None and last_compare_png.is_file():
                draw_files.append({"path": str(last_compare_png.resolve()), "sha256": digest(last_compare_png)})

            draw_prompt = _build_tikz_draw_prompt(
                spec,
                q,
                ans_html,
                has_source_img=bool(src_pngs),
                prev_tex=prev_tex,
                error_feedback=feedback,
            )
            draw_job = TransportJob(
                job_id=f"{stem}_r{rnd}_draw",
                stage="tikz_draw",
                input_sha256=canonical_sha256(
                    {"prompt": draw_prompt, "files": [f["sha256"] for f in draw_files], "model": args.model}
                ),
                model=args.model,
                prompt=draw_prompt,
                files=draw_files,
                output_contract_version="raw_text",
            )
            try:
                if isinstance(transport, ReplayTransport):
                    draw_parsed = transport.execute_job(
                        draw_job,
                        job_dir=jobs_root / "tikz_draw" / draw_job.job_id,
                        allowed_roots=draw_allowed_roots,
                    )
                else:
                    draw_res = transport.run_jobs(
                        [draw_job],
                        jobs_root=jobs_root,
                        allowed_roots=draw_allowed_roots,
                        validate_parsed=lambda _j, p: _extract_tex_from_reply(p, tc_mod) and None,
                        max_attempts=2,
                    )
                    draw_parsed = draw_res[draw_job.job_id]
            except TransportBlockedError:
                raise
            except Exception as exc:
                feedback = f"绘图调用失败：{exc}"
                last_compare_png = None
                write(rdir / "draw_error.json", {"error": str(exc)})
                continue

            try:
                tex_src = _extract_tex_from_reply(draw_parsed, tc_mod)
            except Exception as exc:
                feedback = f"LaTeX 提取失败：{exc}"
                last_compare_png = None
                continue

            tex_path = rdir / f"{stem}.tex"
            tex_path.write_text(tex_src, encoding="utf-8")
            prev_tex = tex_src

            try:
                comp = embed_mod.compile_single_tikz_figure(
                    tex_path=tex_path,
                    stem=stem,
                    figure_spec=spec,
                    tikz_root=rdir,
                    tmp_dir=tmp_dir,
                )
            except Exception as exc:
                feedback = f"本地 XeLaTeX/dvisvgm 编译失败，请修复 TeX 语法与字体配置：\n{type(exc).__name__}: {str(exc)[:1200]}"
                last_compare_png = None
                write(rdir / "compile_error.json", {"error_type": type(exc).__name__, "error": str(exc)})
                continue

            proof_png = Path(comp["proof_png"])
            compare_png = _compose_compare_png(src_pngs, proof_png, rdir / f"compare_{stem}.png", stem)
            last_compare_png = compare_png

            # Fresh Gemini Web Visual Judge on compare_png
            if args.skip_judge:
                verdict, score, issues, fix_inst = "PASS", 90, [], ""
            else:
                judge_prompt = _build_judge_prompt(spec, q, ans_html)
                judge_files = [{"path": str(compare_png.resolve()), "sha256": digest(compare_png)}]
                judge_job = TransportJob(
                    job_id=f"{stem}_r{rnd}_judge",
                    stage="tikz_judge",
                    input_sha256=canonical_sha256(
                        {"prompt": judge_prompt, "files": [f["sha256"] for f in judge_files], "model": args.judge_model}
                    ),
                    model=args.judge_model,
                    prompt=judge_prompt,
                    files=judge_files,
                )
                try:
                    if isinstance(transport, ReplayTransport):
                        judge_parsed = transport.execute_job(
                            judge_job,
                            job_dir=jobs_root / "tikz_judge" / judge_job.job_id,
                            allowed_roots=[work_dir],
                        )
                    else:
                        judge_res = transport.run_jobs(
                            [judge_job],
                            jobs_root=jobs_root,
                            allowed_roots=[work_dir],
                            max_attempts=2,
                        )
                        judge_parsed = judge_res[judge_job.job_id]
                except TransportBlockedError:
                    raise
                except Exception as exc:
                    feedback = f"视觉审校调用失败：{exc}"
                    write(rdir / "judge_error.json", {"error": str(exc)})
                    continue

                verdict = str(judge_parsed.get("verdict") or "FAIL").upper()
                if verdict not in ("PASS", "MINOR_FIXABLE", "FAIL"):
                    verdict = "FAIL"
                score = int(judge_parsed.get("score") or 0)
                issues = judge_parsed.get("issues") or []
                fix_inst = str(judge_parsed.get("fix_instructions") or "")
                write(rdir / "judge.json", judge_parsed)

            cand = {
                "round": rnd,
                "stem": stem,
                "qid": task["qid"],
                "description": spec.get("description") or "",
                "spec_sha256": spec_sha,
                "tex_path": str(tex_path),
                "flat_svg": str(comp["flat_svg"]),
                "proof_png": str(proof_png),
                "compare_png": str(compare_png),
                "verdict": verdict,
                "score": score,
                "issues": issues,
                "fix_instructions": fix_inst,
            }
            candidates.append(cand)
            if verdict == "PASS":
                break
            feedback = f"视觉审校结论：{verdict} (score={score})。\n问题：{issues}\n修改要求：{fix_inst}"

        if not candidates:
            msg = f"Figure {stem} failed across all {args.max_rounds} rounds: {feedback[:400]}"
            if args.continue_on_error:
                print(f"FIGURE_ERROR {stem}: {msg}", file=sys.stderr, flush=True)
                return None, {"stem": stem, "qid": task["qid"], "error": msg}
            raise RuntimeError(msg)

        best = max(candidates, key=lambda c: (_verdict_rank(c["verdict"]), c["score"], c["round"]))
        write(final_path, best)
        return best, None

    draw_errors: list[dict[str, Any]] = []
    blocked_exc: TransportBlockedError | None = None
    if pending_tasks:
        if isinstance(transport, ReplayTransport):
            for task in pending_tasks:
                try:
                    best, err = _process_single_figure(task)
                    if best is not None:
                        finals_by_stem[task["stem"]] = best
                    if err is not None:
                        draw_errors.append(err)
                except TransportBlockedError as exc:
                    blocked_exc = exc
                    break
        else:
            models = [args.model] if args.skip_judge else list(dict.fromkeys([args.model, args.judge_model]))
            try:
                with transport.session(jobs_root=jobs_root, models=models):
                    if concurrency == 1 or len(pending_tasks) == 1:
                        for task in pending_tasks:
                            try:
                                best, err = _process_single_figure(task)
                                if best is not None:
                                    finals_by_stem[task["stem"]] = best
                                if err is not None:
                                    draw_errors.append(err)
                            except TransportBlockedError as exc:
                                blocked_exc = exc
                                break
                    else:
                        first_err: Exception | None = None
                        with ThreadPoolExecutor(max_workers=min(concurrency, len(pending_tasks))) as pool:
                            fut_map = {pool.submit(_process_single_figure, task): task for task in pending_tasks}
                            for fut in as_completed(fut_map):
                                task = fut_map[fut]
                                try:
                                    best, err = fut.result()
                                    if best is not None:
                                        finals_by_stem[task["stem"]] = best
                                    if err is not None:
                                        draw_errors.append(err)
                                except TransportBlockedError as exc:
                                    blocked_exc = exc
                                    for pending_fut in fut_map:
                                        pending_fut.cancel()
                                except Exception as exc:
                                    if args.continue_on_error:
                                        print(f"FIGURE_ERROR {task['stem']}: {exc}", file=sys.stderr, flush=True)
                                        draw_errors.append({"stem": task["stem"], "qid": task["qid"], "error": str(exc)})
                                    elif first_err is None:
                                        first_err = exc
                        if blocked_exc is None and first_err is not None:
                            raise first_err
            except TransportBlockedError as exc:
                blocked_exc = exc

    finals = [finals_by_stem[t["stem"]] for t in selected_tasks if t["stem"] in finals_by_stem]
    write(fig_root / "draw_errors.json", {"count": len(draw_errors), "errors": draw_errors})
    _write_figure_gallery(fig_root, finals)
    if blocked_exc is not None:
        print(f"BLOCKED HARD STOP during draw-figures: {blocked_exc}", file=sys.stderr)
        return blocked_exc.exit_code
    summary = {
        "figures_total": len(finals),
        "pass": sum(1 for f in finals if f["verdict"] == "PASS"),
        "minor": sum(1 for f in finals if f["verdict"] == "MINOR_FIXABLE"),
        "fail": sum(1 for f in finals if f["verdict"] == "FAIL"),
        "errors": len(draw_errors),
        "gallery_html": str(fig_root / "review_gallery.html"),
    }
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    return 0


# ---------------------------------------------------------------------------
# Stage 4: assemble (0 AI)
# ---------------------------------------------------------------------------


def _write_diff_html(out_path: Path, diffs: list[dict[str, Any]]) -> None:
    blocks = []
    for d in diffs:
        blocks.append(
            f"<section class='q'><h2>Q{d['qid']} ({html_escape(d['source_key'])}) — {html_escape(d['source'])}</h2>"
            f"<p class='reason'><b>变更理由：</b>{html_escape(d['reason'])}</p>"
            "<div class='cols'>"
            f"<div class='col'><h4>修改前</h4>{d['old_html']}</div>"
            f"<div class='col'><h4>修改后</h4>{d['new_html']}</div>"
            "</div></section>"
        )
    doc = (
        "<!doctype html><meta charset='utf-8'><title>Answer Audit Rewrite Diff</title>"
        "<style>body{font-family:'SimSun',serif;background:#f5f7f6;padding:18px}"
        ".q{background:#fff;border:1px solid #d4ded9;border-radius:10px;padding:14px;margin-bottom:16px}"
        ".reason{font-family:system-ui,sans-serif;font-size:13px;color:#275240}"
        ".cols{display:grid;grid-template-columns:1fr 1fr;gap:14px}"
        ".col{border:1px solid #e6ece9;border-radius:8px;padding:10px;overflow-x:auto}"
        ".col svg{max-width:100%;height:auto}</style>"
        f"<h1>Answer Audit & Rewrite Diff ({len(diffs)} updated)</h1>{''.join(blocks)}"
    )
    out_path.write_text(doc, encoding="utf-8")


def _write_chunked_sidecars(entries: list[dict[str, Any]], chunks_dir: Path) -> list[Path]:
    if chunks_dir.exists():
        shutil.rmtree(chunks_dir)
    chunks_dir.mkdir(parents=True, exist_ok=True)
    paths: list[Path] = []
    cur: list[dict[str, Any]] = []
    cur_bytes = 256
    for entry in entries:
        sz = len(json.dumps(entry, ensure_ascii=False).encode("utf-8")) + 4
        if cur and cur_bytes + sz > CHUNK_MAX_BYTES:
            p = chunks_dir / f"delta_chunk_{len(paths) + 1:03d}.json"
            write(p, {"format": "math-bank-retrieval", "version": 2, "entries": cur})
            paths.append(p)
            cur = []
            cur_bytes = 256
        cur.append(entry)
        cur_bytes += sz
    if cur:
        p = chunks_dir / f"delta_chunk_{len(paths) + 1:03d}.json"
        write(p, {"format": "math-bank-retrieval", "version": 2, "entries": cur})
        paths.append(p)
    return paths


def cmd_assemble(args: argparse.Namespace) -> int:
    work_dir = Path(args.work_dir).resolve()
    triage = read(work_dir / "triage.json")
    source_ws = Path(triage["summary"]["source_workspace"])
    iso_ws = Path(triage["summary"]["isolated_workspace"])
    iso_db = snapshot_workspace_db(source_ws, iso_ws)  # Fresh isolated snapshot for clean idempotence test
    records = load_usable_records(iso_db)
    embed_mod = _load_embed_module()

    updates_by_qid: dict[int, dict[str, Any]] = {}

    # 1. Auto-fixed MathML-only items
    auto_path = work_dir / "auto_fixed.json"
    if auto_path.is_file():
        for it in read(auto_path).get("items") or []:
            updates_by_qid[int(it["qid"])] = {
                "source": "auto_mathml",
                "reason": it["reason"],
                "answer_html": it["answer_html"],
                "figure_specs": [],
            }

    # 2. Audited rewrites + TikZ embed
    manifest_path = work_dir / "batches/manifest.json"
    jobs_root = work_dir / "web_jobs"
    fig_root = work_dir / "figures"
    keep_count = 0
    pending_batches = []
    if manifest_path.is_file():
        for entry in read(manifest_path)["batches"]:
            bid = entry["batch_id"]
            done_path = jobs_root / "audit" / bid / "completed.json"
            if not done_path.is_file():
                pending_batches.append(bid)
                continue
            batch = read(Path(entry["batch_path"]))
            q_by_id = {int(q["qid"]): q for q in batch["questions"]}
            parsed = read(done_path)["parsed"]
            for r in parsed.get("results") or []:
                qid = int(r["qid"])
                if r.get("action") == "keep":
                    keep_count += 1
                    continue
                q = q_by_id[qid]
                html = str(r["answer_html"])
                orig_svgs = [Path(p).read_text(encoding="utf-8") for p in q["existing_svg_files"]]
                html = restore_kept_svgs(html, orig_svgs)

                specs = r.get("figure_specs") or []
                if specs:
                    rendered_slots: list[tuple[str, str]] = []
                    for sp in specs:
                        stem = sp["stem"]
                        fin_p = fig_root / "items" / stem / "final.json"
                        if not fin_p.is_file():
                            raise FileNotFoundError(f"Q{qid} 缺少已完成插图 {stem} ({fin_p})；请先运行 draw-figures")
                        fin = read(fin_p)
                        if fin["verdict"] == "FAIL" and not args.allow_fail_figures:
                            raise ValueError(f"Q{qid} 插图 {stem} 审校为 FAIL，拒绝装配（请重画或人工复核）")
                        flat_svg = Path(fin["flat_svg"]).read_text(encoding="utf-8")
                        rendered_slots.append((sp["slot"], flat_svg))
                    # Note: if html also contained restored original SVGs, embed_question_figures checks total <svg> count
                    # against len(rendered_slots); handle mixed kept+new SVGs cleanly!
                    if orig_svgs and KEEP_SVG_RE.search(str(r["answer_html"])):
                        slot_map = dict(rendered_slots)
                        html = ans_mod.MARK.sub(lambda m: slot_map[m.group(1).strip()], html)
                        if ans_mod.MARK.search(html):
                            raise ValueError(f"Q{qid} 存在未替换的 TIKZ 槽位")
                    else:
                        html = embed_mod.embed_question_figures(html, rendered_slots, strict_exact_slots=True)

                if ans_mod.MARK.search(html) or KEEP_SVG_RE.search(html):
                    raise ValueError(f"Q{qid} 装配后仍残留未解析占位符")
                sw = ans_mod.audit_answer_soft_warnings(
                    html, question_type=q["question_type"], stem_text=q["plain_text"]
                )
                if sw:
                    raise ValueError(f"Q{qid} 装配后触发软体例告警: {sw}")

                updates_by_qid[qid] = {
                    "source": f"gemini_audit:{bid}",
                    "reason": str(r.get("reason") or ""),
                    "answer_html": html,
                    "figure_specs": specs,
                }

    if pending_batches and not args.allow_partial:
        raise RuntimeError(f"仍有 {len(pending_batches)} 个批次未完成审阅: {pending_batches[:10]}（若需部分装配请加 --allow-partial）")

    # 3. Build delta sidecar entries & sync required assets into isolated_ws
    delta_entries: list[dict[str, Any]] = []
    diffs: list[dict[str, Any]] = []
    needed_assets: set[str] = set()
    for qid in sorted(updates_by_qid):
        rec = records[qid]
        upd = updates_by_qid[qid]
        prof = dict(rec["profile"])
        prof["profile_revision"] = int(prof["profile_revision"]) + 1
        prof["solution_draft"] = {
            "html": upd["answer_html"],
            "origin": rec["draft"].get("origin") or "no_reference_solve",
            "verification": rec["draft"].get("verification") or "self_checked",
        }
        for rel in (prof.get("asset_hashes") or {}).keys():
            needed_assets.add(rel)
        delta_entries.append(prof)
        diffs.append(
            {
                "qid": qid,
                "source_key": rec["source_key"],
                "source": upd["source"],
                "reason": upd["reason"],
                "old_html": str(rec["draft"].get("html") or ""),
                "new_html": upd["answer_html"],
            }
        )

    sync_isolated_assets(source_ws, iso_ws, needed_assets)
    chunks = _write_chunked_sidecars(delta_entries, work_dir / "delta_chunks")

    # 4. Strict source-bound native validate + double idempotent import on isolated_ws!
    total_applied = 0
    for ch in chunks:
        val = run_native_cli(["retrieval", "validate", "--data-dir", str(iso_ws), "--sidecar", str(ch)])
        if not val.get("valid") or not val.get("source_checked") or val.get("style_warnings"):
            raise RuntimeError(f"Isolated native validate failed on {ch.name}: {val}")
        imp1 = run_native_cli(["retrieval", "import", "--data-dir", str(iso_ws), "--sidecar", str(ch)])
        imp2 = run_native_cli(["retrieval", "import", "--data-dir", str(iso_ws), "--sidecar", str(ch)])
        if imp2.get("applied") != 0:
            raise RuntimeError(f"Idempotence check failed on {ch.name}: imp1={imp1}, imp2={imp2}")
        total_applied += int(imp1.get("applied") or 0)

    _write_diff_html(work_dir / "review_diff.html", diffs)
    report = {
        "assembled_at": datetime.now().isoformat(timespec="seconds"),
        "keep_count": keep_count,
        "updated_count": len(delta_entries),
        "isolated_applied": total_applied,
        "chunk_files": [str(p) for p in chunks],
        "review_diff_html": str(work_dir / "review_diff.html"),
        "pending_batches": pending_batches,
    }
    write(work_dir / "assemble_report.json", report)
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return 0


# ---------------------------------------------------------------------------
# Stage 5: apply-live (0 AI, gated)
# ---------------------------------------------------------------------------


def _desktop_running() -> bool:
    proc = subprocess.run(
        ["powershell", "-NoProfile", "-Command", "(Get-Process -Name 'feichang-math' -ErrorAction SilentlyContinue).Count"],
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    txt = (proc.stdout or "").strip()
    return txt.isdigit() and int(txt) > 0


def _checkpoint_closed_db(db_path: Path) -> None:
    """Checkpoint & remove lingering WAL/SHM files on a closed DB so read-only snapshot validate succeeds."""
    conn = sqlite3.connect(str(db_path))
    try:
        busy, _log, _ck = conn.execute("PRAGMA wal_checkpoint(TRUNCATE)").fetchone()
        if busy:
            raise RuntimeError(f"SQLite WAL checkpoint busy on {db_path}; ensure no process holds the database open")
    finally:
        conn.close()


def cmd_apply_live(args: argparse.Namespace) -> int:
    work_dir = Path(args.work_dir).resolve()
    rep_path = work_dir / "assemble_report.json"
    if not rep_path.is_file():
        raise FileNotFoundError(f"Run `assemble` first; missing {rep_path}")
    rep = read(rep_path)
    chunks = [Path(p) for p in rep["chunk_files"]]
    if not chunks:
        print(json.dumps({"applied": 0, "message": "No updated answers to apply"}, ensure_ascii=False))
        return 0

    live_ws = Path(args.live_ws).resolve()
    live_db = live_ws / "bank.sqlite3"
    if _desktop_running():
        raise RuntimeError("检测到 feichang-math.exe 正在运行，请先关闭桌面程序后再执行 apply-live。")

    # Backup live DB to F-drive via online SQLite backup API (captures any WAL frames safely)
    ts = datetime.now().strftime("%Y%m%d_%H%M%S")
    bdir = work_dir / "backups"
    bdir.mkdir(parents=True, exist_ok=True)
    backup_path = bdir / f"bank.sqlite3.pre_apply_{ts}.bak"
    src_conn = sqlite3.connect(f"file:{live_db}?mode=ro", uri=True)
    bak_conn = sqlite3.connect(str(backup_path))
    try:
        src_conn.backup(bak_conn)
        bak_conn.execute("PRAGMA journal_mode=DELETE")
        bak_conn.commit()
    finally:
        src_conn.close()
        bak_conn.close()

    # Flush & cleanly close WAL/SHM (e.g. left by mode=ro snapshot) before frozen-snapshot retrieval validate
    _checkpoint_closed_db(live_db)

    # Check source-bound validation BEFORE importing any chunk
    for ch in chunks:
        val = run_native_cli(["retrieval", "validate", "--data-dir", str(live_ws), "--sidecar", str(ch)])
        if not val.get("valid") or not val.get("source_checked") or val.get("style_warnings"):
            raise RuntimeError(f"Live source-bound validate failed on {ch.name}: {val}")

    total_applied = 0
    for ch in chunks:
        imp1 = run_native_cli(["retrieval", "import", "--data-dir", str(live_ws), "--sidecar", str(ch)])
        imp2 = run_native_cli(["retrieval", "import", "--data-dir", str(live_ws), "--sidecar", str(ch)])
        if imp2.get("applied") != 0:
            raise RuntimeError(f"Live idempotence failed on {ch.name}: imp1={imp1}, imp2={imp2}")
        total_applied += int(imp1.get("applied") or 0)

    # Checkpoint WAL & verify integrity
    conn = sqlite3.connect(str(live_db))
    try:
        conn.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        quick = conn.execute("PRAGMA quick_check").fetchall()
        fks = conn.execute("PRAGMA foreign_key_check").fetchall()
        rp_states = conn.execute("SELECT json_extract(payload,'$.state'), COUNT(*) FROM retrieval_profiles GROUP BY 1").fetchall()
        edges = conn.execute("SELECT COUNT(*) FROM recommendation_edges").fetchone()[0]
    finally:
        conn.close()

    if quick != [("ok",)] or fks:
        raise RuntimeError(f"Post-apply SQLite integrity failed: quick={quick}, fks={fks}")

    out = {
        "applied_at": datetime.now().isoformat(timespec="seconds"),
        "backup_path": str(backup_path),
        "live_db_sha256": digest(live_db),
        "total_applied": total_applied,
        "quick_check": "ok",
        "foreign_key_check": "ok",
        "retrieval_profiles_states": rp_states,
        "recommendation_edges": edges,
    }
    write(work_dir / "apply_live_report.json", out)
    print(json.dumps(out, ensure_ascii=False, indent=2))
    return 0


# ---------------------------------------------------------------------------
# status (0 AI)
# ---------------------------------------------------------------------------


def cmd_status(args: argparse.Namespace) -> int:
    work_dir = Path(args.work_dir).resolve()
    out: dict[str, Any] = {"work_dir": str(work_dir)}
    if (work_dir / "triage.json").is_file():
        out["init"] = read(work_dir / "triage.json")["summary"]
    if (work_dir / "batches/manifest.json").is_file():
        man = read(work_dir / "batches/manifest.json")
        out["pack"] = man["summary"]
        done_b = [
            b["batch_id"]
            for b in man["batches"]
            if (work_dir / "web_jobs/audit" / b["batch_id"] / "completed.json").is_file()
        ]
        out["audit"] = {"completed_batches": len(done_b), "total_batches": len(man["batches"])}
    if (work_dir / "figures/manifest.json").is_file():
        fman = read(work_dir / "figures/manifest.json")
        stems = fman["stems"]
        done_f = [s for s in stems if (work_dir / "figures/items" / s / "final.json").is_file()]
        out["figures"] = {"completed": len(done_f), "total": len(stems)}
    if (work_dir / "assemble_report.json").is_file():
        out["assemble"] = read(work_dir / "assemble_report.json")
    if (work_dir / "apply_live_report.json").is_file():
        out["apply_live"] = read(work_dir / "apply_live_report.json")
    print(json.dumps(out, ensure_ascii=False, indent=2))
    return 0


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description="Script-first Gemini Web Answer Audit, Rewrite & TikZ Pipeline")
    sub = p.add_subparsers(dest="cmd", required=True)

    p_init = sub.add_parser("init", help="Snapshot DB & triage all usable answers (0 AI)")
    p_init.add_argument("--work-dir", required=True)
    p_init.add_argument("--source-ws", default=str(DEFAULT_WORKSPACE))
    p_init.set_defaults(func=cmd_init)

    p_pack = sub.add_parser("pack", help="Auto-fix MathML-only items & pack Gemini audit batches (0 AI)")
    p_pack.add_argument("--work-dir", required=True)
    p_pack.add_argument("--scope", default="tier0", choices=["tier0", "tier1", "tier0+1", "all"])
    p_pack.add_argument("--qids", default="", help="Explicit comma-separated QIDs (overrides --scope)")
    p_pack.add_argument("--qids-file", default="", help="Path to file listing explicit QIDs (overrides --scope/--qids)")
    p_pack.add_argument("--offset", type=int, default=0)
    p_pack.add_argument("--limit", type=int, default=0)
    p_pack.add_argument("--skip-auto-mathml", action="store_true")
    p_pack.add_argument("--batch-size", type=int, default=8)
    p_pack.add_argument("--text-batch-size", type=int, default=12)
    p_pack.add_argument("--max-images", type=int, default=8)
    p_pack.set_defaults(func=cmd_pack)

    p_run = sub.add_parser("run-audit", help="Run Gemini Web audit/rewrite batches with inline QA")
    p_run.add_argument("--work-dir", required=True)
    p_run.add_argument("--model", default=DEFAULT_MODEL)
    p_run.add_argument("--batch-ids", default="")
    p_run.add_argument("--concurrency", type=int, default=DEFAULT_CONCURRENCY, help=f"Concurrent Gemini Web slots (1-{MAX_CONCURRENCY}, default {DEFAULT_CONCURRENCY})")
    p_run.add_argument("--max-attempts", type=int, default=3)
    p_run.add_argument("--wait-seconds", type=int, default=120)
    p_run.add_argument("--continue-on-error", action="store_true")
    p_run.add_argument("--replay-dir", default="")
    p_run.set_defaults(func=cmd_run_audit)

    p_fig = sub.add_parser("draw-figures", help="Generate TikZ via Gemini Web, compile locally, judge visually")
    p_fig.add_argument("--work-dir", required=True)
    p_fig.add_argument("--model", default=DEFAULT_MODEL)
    p_fig.add_argument("--judge-model", default=DEFAULT_MODEL)
    p_fig.add_argument("--stems", default="")
    p_fig.add_argument("--concurrency", type=int, default=DEFAULT_CONCURRENCY, help=f"Concurrent Gemini Web slots (1-{MAX_CONCURRENCY}, default {DEFAULT_CONCURRENCY})")
    p_fig.add_argument("--max-rounds", type=int, default=3)
    p_fig.add_argument("--wait-seconds", type=int, default=120)
    p_fig.add_argument("--skip-judge", action="store_true")
    p_fig.add_argument("--force", action="store_true")
    p_fig.add_argument("--continue-on-error", action="store_true")
    p_fig.add_argument("--replay-dir", default="")
    p_fig.set_defaults(func=cmd_draw_figures)

    p_asm = sub.add_parser("assemble", help="Embed SVGs, native validate, isolated idempotent import, diff HTML (0 AI)")
    p_asm.add_argument("--work-dir", required=True)
    p_asm.add_argument("--allow-partial", action="store_true")
    p_asm.add_argument("--allow-fail-figures", action="store_true")
    p_asm.set_defaults(func=cmd_assemble)

    p_app = sub.add_parser("apply-live", help="Backup & apply verified delta sidecar to live workspace (0 AI)")
    p_app.add_argument("--work-dir", required=True)
    p_app.add_argument("--live-ws", default=str(DEFAULT_WORKSPACE))
    p_app.set_defaults(func=cmd_apply_live)

    p_st = sub.add_parser("status", help="Show pipeline status JSON (0 AI)")
    p_st.add_argument("--work-dir", required=True)
    p_st.set_defaults(func=cmd_status)

    return p


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    return int(args.func(args))


if __name__ == "__main__":
    raise SystemExit(main())
