"""Step 7: Global 2,160-question bidirectional Top-12 edge backfill (deterministic mirror + Web Gemini).

After all 7 waves are committed in work/ws_current:
1. Computes Top-12 candidates across ALL usable questions (all 2,160 profiles).
2. Finds every (source_key, target_key) missing from merged/v2_merged_edges.json (old -> new gaps).
3. Deterministically mirrors any missing (A -> B) whose reverse (B -> A) is already finalized and symmetric.
4. Sends ONLY the remaining genuinely unjudged pairs (undirected-deduped!) to Web Gemini (gemini-neon-task).
5. Hydrates, enforces firewalls & lint, merges into merged/v2_merged_edges.json, and runs full native
   edges-validate + double idempotent edges-import + WAL checkpoint + edges-export round-trip!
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
from datetime import date
from pathlib import Path
from PIL import Image, ImageDraw

from common import *
from cumulative import import_twice
from lint_edges import lint_entries, valid_scopes
from math_text import html_to_readable
from importlib import import_module

_e05 = import_module("05a_run_neon_edges")
GLOBAL_DIR = ROOT / "global_backfill"
FORMAL_DB = PROJECT / "dev-runtime/test-data/workspace/bank.sqlite3"


TOP_K = 12
PROFILE_COUNT = 2160
SNAPSHOT_PATHS = {
    "sidecar_sha256": MERGED / "v2_merged_sidecar.json",
    "edges_sha256": MERGED / "v2_merged_edges.json",
}
DIRECTIONAL_REASON = re.compile(
    r"本题|候选题|源题|目标题|前者|后者|[ABＡＢ甲乙]\s*题", re.IGNORECASE
)
DIFF_SIDES = re.compile(
    r"\s*(?:本题|源题)[：:]\s*(.+?)；\s*候选题[：:]\s*(.+?)\s*", re.S
)
SIDE_LABEL = re.compile(r"(?:本题|源题|候选题)[：:]")


def snapshot_hashes() -> dict:
    return {key: digest(path) for key, path in SNAPSHOT_PATHS.items()}


def require_current_snapshot(plan: dict) -> None:
    if snapshot_hashes() != {key: plan[key] for key in SNAPSHOT_PATHS}:
        raise ValueError("Merged snapshot changed; rebuild the S7 plan before publishing")


def input_plan(model: str, pair_limit: int, top_k: int = TOP_K, external_mirrored: Path | None = None) -> dict:
    inputs = {
        **snapshot_hashes(),
        "model": model,
        "pair_limit": pair_limit,
        "top_k": top_k,
        "grid_pack": "v2_2x2",
    }
    if external_mirrored is not None:
        inputs["external_mirrored_sha256"] = digest(external_mirrored)
    packed = json.dumps(inputs, sort_keys=True, separators=(",", ":")).encode("utf8")
    return {**inputs, "plan_fingerprint": hashlib.sha256(packed).hexdigest()}


def file_metadata(st) -> dict:
    return {
        "size": st.st_size, "mtime_ns": st.st_mtime_ns, "ctime_ns": st.st_ctime_ns,
        "inode": st.st_ino, "device": st.st_dev,
    }


def formal_snapshot() -> dict:
    if WS.resolve() == FORMAL_DB.parent.resolve() or os.path.samefile(
        WS / "bank.sqlite3", FORMAL_DB
    ):
        raise ValueError("S7 workspace aliases the protected database")
    records = {}
    for path in (FORMAL_DB, *(FORMAL_DB.with_name(FORMAL_DB.name + s) for s in ("-wal", "-shm"))):
        try:
            before = path.stat()
        except FileNotFoundError:
            if path == FORMAL_DB:
                raise
            records[path.name] = None
            continue
        checksum = digest(path)
        after = path.stat()
        if file_metadata(before) != file_metadata(after):
            raise ValueError(f"Protected database changed during hashing: {path}")
        records[path.name] = {**file_metadata(after), "sha256": checksum}
    return records


def require_formal_snapshot(expected: dict) -> dict:
    actual = formal_snapshot()
    if actual != expected:
        raise ValueError("Protected database or SQLite side files changed during S7")
    return actual


def require_complete_profiles() -> tuple[dict[str, dict], dict[int, dict]]:
    entries = read(SNAPSHOT_PATHS["sidecar_sha256"])["entries"]
    profiles = {e["source_key"]: e for e in entries}
    if len(entries) != PROFILE_COUNT or len(profiles) != PROFILE_COUNT:
        raise ValueError(f"S7 requires {PROFILE_COUNT} unique profiles, got {len(entries)} rows / {len(profiles)} keys")

    with closing(sqlite3.connect((RO / "bank.sqlite3").resolve().as_uri() + "?mode=ro&immutable=1", uri=True)) as db:
        rows = db.execute("select id, source_key, payload from questions order by id").fetchall()
    if len(rows) != PROFILE_COUNT or {sk for _, sk, _ in rows} != profiles.keys():
        raise ValueError("Merged profiles do not match the complete read-only question snapshot")

    expected_count = PROFILE_COUNT - sum(WAVES.values())
    wave_keys = set()
    for name, count in WAVES.items():
        folder = wave(name)
        expected_count += count
        records = (folder / "audit/commit.json", folder / "commit.json")
        commits = [read(path) for path in records if path.is_file()]
        # 05 itself writes audit/commit.json before independent S6 closure.
        closed = any(
            c.get("wave") == name and c.get("profiles") == expected_count
            and (
                isinstance(c.get("closure_summary"), dict)
                or isinstance(c.get("audit_closure"), dict)
                or (name == "w4_weekend" and c.get("validation", {}).get("roundtrip_exact_match") is True
                    and c.get("validation", {}).get("concept_firewall", {}).get("cumulative_violations") == 0)
            )
            for c in commits
        )
        if not closed:
            raise ValueError(f"Missing S6 closure receipt for {name}")
        wave_entries = read(folder / "sidecar.json")["entries"]
        keys = {e["source_key"] for e in wave_entries}
        if (len(wave_entries) != count or len(keys) != count
                or not keys <= profiles.keys() or keys & wave_keys):
            raise ValueError(f"Wave profile membership mismatch: {name}")
        wave_keys.update(keys)
    return profiles, {qid: {"source_key": sk, "pages": json.loads(raw)["pages"]} for qid, sk, raw in rows}


def pair_key(e: dict) -> tuple[str, str]:
    return e["source_key"], e["target_key"]


def edge_key(e: dict) -> tuple[str, str, str, str]:
    return e["source_key"], e["source_scope"], e["target_key"], e["target_scope"]


def bindings_match(edge: dict, docs: dict[str, dict]) -> bool:
    for prefix in ("source", "target"):
        doc = docs.get(edge[prefix + "_key"])
        if doc is None or any(
            edge.get(prefix + "_" + field) != doc[doc_field]
            for field, doc_field in (("digest", "content_digest"), ("asset_hashes", "asset_hashes"))
        ):
            return False
    return True


def mirror_edge(reverse: dict, docs: dict[str, dict], profiles: dict[str, dict]) -> dict | None:
    reason = reverse.get("reason_zh") or ""
    sides = DIFF_SIDES.fullmatch(reverse.get("diff_zh") or "")
    if (not sides or not all(part.strip() for part in sides.groups())
            or any(SIDE_LABEL.search(part) for part in sides.groups())
            or not 15 <= len(reason.strip()) <= 80 or DIRECTIONAL_REASON.search(reason)
            or not bindings_match(reverse, docs)):
        return None
    old_source, old_target = pair_key(reverse)
    if (reverse["source_scope"] not in valid_scopes(profiles[old_source])
            or reverse["target_scope"] not in valid_scopes(profiles[old_target])):
        return None
    if reverse["tier"] not in _e05.VALID_TIERS or not _e05.symmetric_for_prior_reuse(
        profiles[old_target], profiles[old_source], reverse["tier"]
    ):
        return None
    mirrored = {
        **reverse,
        "source_key": old_target,
        "source_scope": reverse["target_scope"],
        "target_key": old_source,
        "target_scope": reverse["source_scope"],
        "source_digest": reverse["target_digest"],
        "source_asset_hashes": reverse["target_asset_hashes"],
        "target_digest": reverse["source_digest"],
        "target_asset_hashes": reverse["source_asset_hashes"],
        "diff_zh": f"本题：{sides[2]}；候选题：{sides[1]}",
        "judged_at": date.today().isoformat(),
        "provenance": "全库 S7 确定性逆边镜像补齐；top12",
    }
    bad_codes = {"cross_grade_8a_to_8b_default", "ch16_ch17_reverse_default", "asymmetric_multipart_whole_default"}
    for entry in (reverse, mirrored):
        report = lint_entries([entry], profiles)
        if report["error_count"] or bad_codes.intersection(report["warning_types"]):
            return None
    return mirrored


def _is_8b(prof: dict) -> bool:
    return any(n.startswith("pep:8b:") for n in (prof.get("curriculum_nodes") or []))


def _is_8a_only(prof: dict) -> bool:
    ns = prof.get("curriculum_nodes") or []
    return any(n.startswith("pep:8a:") for n in ns) and not _is_8b(prof)


def _ch1617(prof: dict) -> str:
    ns = " ".join(prof.get("curriculum_nodes") or [])
    if "16." in ns or "ch16" in ns:
        return "16"
    if "17." in ns or "ch17" in ns:
        return "17"
    return ""


def hydrate_external_mirror(
    ext: dict, reverse: dict, docs_by_key: dict[str, dict], profiles: dict[str, dict]
) -> dict | None:
    sk, tk = ext["source_key"], ext["target_key"]
    if (
        sk != reverse["target_key"]
        or tk != reverse["source_key"]
        or ext["source_scope"] != reverse["target_scope"]
        or ext["target_scope"] != reverse["source_scope"]
        or ext["tier"] != reverse["tier"]
    ):
        return None
    if _is_8a_only(profiles[sk]) and _is_8b(profiles[tk]):
        return None
    if {_ch1617(profiles[sk]), _ch1617(profiles[tk])} == {"16", "17"}:
        return None
    reason = (ext.get("reason_zh") or "").strip()
    diff = (ext.get("diff_zh") or "").strip()
    if not (15 <= len(reason) <= 80) or DIRECTIONAL_REASON.search(reason):
        return None
    m_diff = DIFF_SIDES.fullmatch(diff)
    if not m_diff or SIDE_LABEL.search(m_diff[1]) or SIDE_LABEL.search(m_diff[2]):
        return None
    if not bindings_match(reverse, docs_by_key):
        return None
    hydrated = {
        "source_key": sk,
        "source_scope": ext["source_scope"],
        "target_key": tk,
        "target_scope": ext["target_scope"],
        "tier": ext["tier"],
        "reason_zh": reason,
        "diff_zh": f"本题：{m_diff[1].strip()}；候选题：{m_diff[2].strip()}",
        "source_digest": docs_by_key[sk]["content_digest"],
        "source_asset_hashes": docs_by_key[sk]["asset_hashes"],
        "target_digest": docs_by_key[tk]["content_digest"],
        "target_asset_hashes": docs_by_key[tk]["asset_hashes"],
        "judged_at": date.today().isoformat(),
        "provenance": "全库 S7 已审逆边方向改写补齐；top12",
    }
    bad_codes = {"cross_grade_8a_to_8b_default", "ch16_ch17_reverse_default", "asymmetric_multipart_whole_default"}
    rep = lint_entries([hydrated], profiles)
    if rep["error_count"] or bad_codes.intersection(rep["warning_types"]):
        return None
    return hydrated


def collect_global_candidates(profiles: dict[str, dict], question_docs: dict[int, dict], plan: dict, run_dir: Path):
    usable_ids = [qid for qid, q in question_docs.items() if profiles[q["source_key"]]["status"] == "usable"]
    if not usable_ids:
        raise ValueError("S7 has no usable source questions")
    cand_fp = hashlib.sha256(f"{plan['sidecar_sha256']}:{plan['top_k']}".encode("utf8")).hexdigest()
    cand_dir = GLOBAL_DIR / "cand_cache" / f"{plan['sidecar_sha256'][:16]}_k{plan['top_k']}"
    cand_dir.mkdir(parents=True, exist_ok=True)
    docs_by_id = {}
    all_pairs = {}
    for i in range(0, len(usable_ids), 250):
        chunk = usable_ids[i : i + 250]
        cp = cand_dir / f"cand_{i // 250 + 1}.json"
        cached = read(cp) if cp.exists() else {}
        if cached.get("cand_fingerprint") == cand_fp and cached.get("source_ids") == chunk:
            c = cached["candidates"]
        else:
            raw_path = cp.with_suffix(".raw.json")
            try:
                c = native_file("candidates", WS, raw_path, "--top-k", str(plan["top_k"]),
                                "--ids", ",".join(map(str, chunk)))
            finally:
                raw_path.unlink(missing_ok=True)
        actual_ids = [int(source["id"]) for source in c["sources"]]
        if len(actual_ids) != len(chunk) or set(actual_ids) != set(chunk):
            raise ValueError(f"S7 candidate source coverage mismatch: {cp.name}, missing={sorted(set(chunk)-set(actual_ids))}, extra={sorted(set(actual_ids)-set(chunk))}")
        for raw_doc in c["documents"]:
            did = int(raw_doc["id"])
            source = question_docs[did]
            prof = profiles[source["source_key"]]
            if (raw_doc["source_key"] != source["source_key"]
                    or raw_doc["content_digest"] != prof["content_digest"]
                    or raw_doc["asset_hashes"] != prof["asset_hashes"]):
                raise ValueError(f"S7 candidate snapshot binding mismatch: {source['source_key']}")
            doc = {**raw_doc, "pages": source["pages"], "solution_draft": prof["solution_draft"]}
            if did in docs_by_id and docs_by_id[did] != doc:
                raise ValueError(f"Inconsistent candidate document between chunks: {did}")
            docs_by_id[did] = doc
        for source in c["sources"]:
            sid = int(source["id"])
            for cand in source["candidates"]:
                cid = int(cand["id"])
                if sid != cid:
                    all_pairs[(docs_by_id[sid]["source_key"], docs_by_id[cid]["source_key"])] = (sid, cid)
        if cached.get("cand_fingerprint") != cand_fp or cached.get("source_ids") != chunk:
            write(cp, {"cand_fingerprint": cand_fp, "source_ids": chunk, "candidates": c})

    return all_pairs, docs_by_id, {d["source_key"]: d for d in docs_by_id.values()}


def _ordered_assets(d: dict) -> list[str]:
    assets = sorted(d.get("asset_hashes") or {})
    if len(assets) <= 1:
        return assets
    html = "\n".join(pg.get("html") or "" for pg in d.get("pages") or [])
    pos = {ak: html.find(Path(ak).name) for ak in assets}
    return sorted(assets, key=lambda ak: (pos[ak] if pos[ak] >= 0 else 10**9, ak))


def _load_asset_rgb(ak: str) -> Image.Image:
    src = WS / "assets" / Path(ak).name
    if src.suffix.lower() == ".svg":
        png_src = WORK / "svg_png" / (src.stem + ".png")
        if not png_src.is_file():
            render([src], WORK / "svg_png")
        src = png_src
    with Image.open(src) as im:
        rgba = im.convert("RGBA")
        bg = Image.new("RGBA", rgba.size, (255, 255, 255, 255))
        bg.alpha_composite(rgba)
        return bg.convert("RGB")


def render_question_image_sheet(d: dict, out: Path) -> str | None:
    assets = _ordered_assets(d)
    if not assets:
        return None
    imgs = [_load_asset_rgb(ak) for ak in assets]
    if len(imgs) == 1:
        imgs[0].save(out, "PNG")
        return out.name
    cols = 2
    rows = (len(imgs) + cols - 1) // cols
    cell_w = max(im.width for im in imgs)
    cell_h = max(im.height for im in imgs)
    pad, label_h = 16, 22
    sheet_w = cols * (cell_w + pad) + pad
    sheet_h = rows * (cell_h + label_h + pad) + pad
    sheet = Image.new("RGB", (sheet_w, sheet_h), (255, 255, 255))
    draw = ImageDraw.Draw(sheet)
    for i, im in enumerate(imgs):
        r, c = divmod(i, cols)
        x = pad + c * (cell_w + pad)
        y = pad + r * (cell_h + label_h + pad)
        draw.text((x + 2, y + 2), f"[Fig {i + 1}]", fill=(0, 0, 0))
        sheet.paste(im, (x, y + label_h))
    sheet.save(out, "PNG")
    return out.name


def _fit_tile(im: Image.Image, max_dim: int = 680) -> Image.Image:
    if max(im.width, im.height) <= max_dim:
        return im
    scale = max_dim / max(im.width, im.height)
    return im.resize((max(1, int(im.width * scale)), max(1, int(im.height * scale))), Image.Resampling.LANCZOS)


def render_grid_sheet(items: list[tuple[int, dict]], out: Path) -> dict[int, str]:
    """Render up to 4 single-image questions into a crisp labeled 2x2 PNG grid."""
    quads = ["左上", "右上", "左下", "右下"]
    tiles = [(did, _fit_tile(_load_asset_rgb(_ordered_assets(d)[0]))) for did, d in items]
    if len(tiles) == 1:
        did, im = tiles[0]
        im.save(out, "PNG")
        return {did: out.name}
    cols = 2
    rows = (len(tiles) + cols - 1) // cols
    cell_w = max(im.width for _, im in tiles)
    cell_h = max(im.height for _, im in tiles)
    pad, banner_h = 16, 26
    sheet_w = cols * (cell_w + pad) + pad
    sheet_h = rows * (cell_h + banner_h + pad) + pad
    sheet = Image.new("RGB", (sheet_w, sheet_h), (255, 255, 255))
    draw = ImageDraw.Draw(sheet)
    loc_map: dict[int, str] = {}
    for i, (did, im) in enumerate(tiles):
        r, c = divmod(i, cols)
        x = pad + c * (cell_w + pad)
        y = pad + r * (cell_h + banner_h + pad)
        draw.rectangle([x, y, x + cell_w, y + banner_h - 2], fill=(235, 240, 248))
        draw.text((x + 6, y + 5), f"[Q{did}] ({quads[i]})", fill=(0, 0, 0))
        sheet.paste(im, (x, y + banner_h))
        loc_map[did] = f"{out.name}[{quads[i]} Q{did}]"
    sheet.save(out, "PNG")
    return loc_map


def cluster_image_tasks(img_tasks: list[dict], docs_by_id: dict[int, dict], max_pngs: int = 8, max_pairs: int = 45) -> list[list[dict]]:
    """Greedily pack image tasks maximizing shared image questions (single-img=1/4 PNG via 2x2 grid, multi-img=1 full PNG)."""
    def q_png_count(qids: set[int]) -> int:
        multi = sum(1 for q in qids if len(docs_by_id[q].get("asset_hashes") or {}) >= 2)
        single = len(qids) - multi
        return multi + (single + 3) // 4

    def task_qids(t: dict) -> set[int]:
        return {did for did in (t["a_id"], t["b_id"]) if docs_by_id[did].get("asset_hashes")}

    deg = Counter(q for t in img_tasks for q in task_qids(t))
    pool = list(range(len(img_tasks)))
    t_qids = [task_qids(t) for t in img_tasks]
    for i, qs in enumerate(t_qids):
        if q_png_count(qs) > max_pngs:
            t = img_tasks[i]
            raise ValueError(f"Over {max_pngs} PNG sheets for single S7 pair {t['a_key']} -> {t['b_key']}")

    batches: list[list[dict]] = []
    remaining = set(pool)
    while remaining:
        seed = max(remaining, key=lambda i: (sum(deg[q] for q in t_qids[i]), -i))
        remaining.remove(seed)
        cur = [img_tasks[seed]]
        cur_qs = set(t_qids[seed])
        while remaining and len(cur) < max_pairs:
            best_i = None
            best_key = None
            for i in remaining:
                qs = t_qids[i]
                cand_qs = cur_qs | qs
                if q_png_count(cand_qs) > max_pngs:
                    continue
                added_qs = len(cand_qs) - len(cur_qs)
                overlap = len(qs & cur_qs)
                key = (-added_qs, overlap, sum(deg[q] for q in qs), -i)
                if best_key is None or key > best_key:
                    best_key = key
                    best_i = i
            if best_i is None:
                break
            remaining.remove(best_i)
            cur.append(img_tasks[best_i])
            cur_qs |= t_qids[best_i]
        batches.append(cur)
    return batches


def build_backfill_plan(plan: dict, run_dir: Path, external_mirrored: Path | None = None):
    require_current_snapshot(plan)
    profiles, question_docs = require_complete_profiles()
    existing = read(SNAPSHOT_PATHS["edges_sha256"])["entries"]
    existing_by_pair = {}
    for e in existing:
        existing_by_pair.setdefault(pair_key(e), []).append(e)

    all_pairs, docs_by_id, docs_by_key = collect_global_candidates(profiles, question_docs, plan, run_dir)
    missing = {k: v for k, v in all_pairs.items() if k not in existing_by_pair}

    ext_by_pair: dict[tuple[str, str], dict] = {}
    if external_mirrored is not None:
        ext_doc = read(external_mirrored)
        for item in ext_doc.get("entries") or []:
            k = (item["source_key"], item["target_key"])
            if k in ext_by_pair:
                raise ValueError(f"Duplicate external mirrored pair: {k}")
            ext_by_pair[k] = item

    mirrored: list[dict] = []
    mirrored_pairs: set[tuple[str, str]] = set()
    ext_used = 0
    for (sk, tk) in sorted(missing):
        rev_list = existing_by_pair.get((tk, sk))
        if len(rev_list or ()) == 1:
            edge = mirror_edge(rev_list[0], docs_by_key, profiles)
            if edge is None and (sk, tk) in ext_by_pair and (tk, sk) not in missing:
                edge = hydrate_external_mirror(ext_by_pair[(sk, tk)], rev_list[0], docs_by_key, profiles)
                if edge is None:
                    raise ValueError(f"External mirrored edge failed strict verification: {(sk, tk)}")
                ext_used += 1
            if edge is not None:
                mirrored.append(edge)
                mirrored_pairs.add((sk, tk))
    if external_mirrored is not None and ext_used != len(ext_by_pair):
        unused = sorted(set(ext_by_pair) - mirrored_pairs)[:5]
        raise ValueError(f"External mirrored count mismatch: used={ext_used}, provided={len(ext_by_pair)}, unused_sample={unused}")

    tasks = []
    covered = set(mirrored_pairs)
    for (sk, tk), (sid, cid) in sorted(missing.items(), key=lambda kv: kv[1]):
        if (sk, tk) in covered:
            continue
        is_mutual = (tk, sk) in missing and (tk, sk) not in covered
        a_imgs = [f"Q{sid}"] if (docs_by_id[sid].get("asset_hashes") or {}) else []
        b_imgs = [f"Q{cid}"] if (docs_by_id[cid].get("asset_hashes") or {}) else []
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
    assert covered == set(missing)

    broot = run_dir / "neon_batches"
    broot.mkdir(parents=True, exist_ok=True)
    write(broot / "mirrored_edges.json", {"plan_fingerprint": plan["plan_fingerprint"], "entries": mirrored})

    text_tasks = [t for t in tasks if not t["has_img"]]
    img_tasks = [t for t in tasks if t["has_img"]]
    groups = []
    for i in range(0, len(text_tasks), plan["pair_limit"]):
        groups.append(("text", text_tasks[i : i + plan["pair_limit"]]))
    for grp in cluster_image_tasks(img_tasks, docs_by_id, max_pngs=8, max_pairs=45):
        groups.append(("img", grp))

    manifest = []
    for idx, (kind, grp) in enumerate(groups, 1):
        bid = f"gb{idx:03d}_{kind}"
        bdir = broot / bid
        bdir.mkdir(parents=True, exist_ok=True)
        files = [PIPE / "EDGE_GUIDE_V2.md"]
        doc_ids = sorted({t["a_id"] for t in grp} | {t["b_id"] for t in grp})
        doc_to_img_note: dict[int, str] = {}
        img_cnt = 0
        single_img_docs = []
        for did in doc_ids:
            d = docs_by_id[did]
            n_raw = len(d.get("asset_hashes") or {})
            if n_raw == 0:
                continue
            if n_raw >= 2:
                img_cnt += 1
                out = bdir / f"IMG_{img_cnt:02d}_Q{did}.png"
                fname = render_question_image_sheet(d, out)
                if fname:
                    files.append(out)
                    doc_to_img_note[did] = f"{fname}（含{n_raw}幅拼图）"
            else:
                single_img_docs.append((did, d))
        for j in range(0, len(single_img_docs), 4):
            sub = single_img_docs[j : j + 4]
            img_cnt += 1
            out = bdir / (f"GRID_{img_cnt:02d}.png" if len(sub) > 1 else f"IMG_{img_cnt:02d}_Q{sub[0][0]}.png")
            loc_map = render_grid_sheet(sub, out)
            files.append(out)
            doc_to_img_note.update(loc_map)

        lines = [f"# S7 全库2160题双向补判批次 {bid}（共 {len(grp)} 组题对）", "## 一、涉及题目卡片"]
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
            img_note = doc_to_img_note.get(did) or "无"
            lines.append(
                f"### Q{did} | {d['source_key']} | {prof['domain']} | 节点:{','.join(prof.get('curriculum_nodes') or [])} | 附图:{img_note}\n"
                f"- 分类与合法分问：{p_desc}\n"
                f"- 题干：{stem}\n"
                f"- 解答要点：{ans}"
            )

        lines.append("## 二、待判题对清单")
        pair_records = []
        for pidx, t in enumerate(grp, 1):
            pid = f"P{pidx:03d}"
            mode = "双向(A↔B)" if t["bidirectional"] else "单向(A→B)"
            lines.append(f"- `{pid}`: Q{t['a_id']} → Q{t['b_id']} [{mode}]")
            pair_records.append({**t, "pair_id": pid})

        md = bdir / "pairs.md"
        md.write_text("\n\n".join(lines), encoding="utf8")
        files.append(md)
        if len(files) > 10 or not all(path.is_file() for path in files):
            raise ValueError(f"Invalid S7 attachments for {bid}: {len(files)} files")
        manifest.append({
            "batch_id": bid,
            "kind": kind,
            "pair_count": len(pair_records),
            "directed_count": sum(2 if p["bidirectional"] else 1 for p in pair_records),
            "n_images": len(files) - 2,
            "upload_files": [str(f) for f in files],
            "pairs": pair_records,
        })

    summary = {
        **plan,
        "total_profiles": len(profiles),
        "usable_profiles": sum(1 for p in profiles.values() if p["status"] == "usable"),
        "existing_edges": len(existing),
        "global_top12_pairs": len(all_pairs),
        "missing_directed_pairs": len(missing),
        "mirrored_from_existing_reverse": len(mirrored),
        "remaining_unique_pairs_for_web": len(tasks),
        "batches": len(manifest),
        "text_batches": sum(1 for b in manifest if b["kind"] == "text"),
        "img_batches": sum(1 for b in manifest if b["kind"] == "img"),
    }
    write(broot / "manifest.json", {**plan, "missing_pairs": sorted(missing), "batches": manifest})
    write(broot / "plan_summary.json", summary)
    require_current_snapshot(plan)
    return summary, manifest, docs_by_key, profiles, set(missing)


def is_blocked(resp: dict) -> bool:
    def blocked_value(value):
        return value is True or (isinstance(value, str) and bool(
            re.search(r"\b(?:auth_failed|blocked)\b", value, re.IGNORECASE)
        ))
    error = resp.get("error")
    return (
        blocked_value(resp.get("blocked"))
        or blocked_value(resp.get("status"))
        or blocked_value(resp.get("type"))
        or blocked_value(error)
        or (isinstance(error, dict) and any(
            blocked_value(error.get(key)) for key in ("blocked", "status", "type", "kind", "code")
        ))
    )


def expected_batch_pairs(batch: dict) -> set[tuple[str, str]]:
    pairs = set()
    for record in batch["pairs"]:
        key = (record["a_key"], record["b_key"])
        pairs.add(key)
        if record["bidirectional"]:
            pairs.add(key[::-1])
    return pairs


def verify_new_entries(entries: list[dict], expected: set, docs: dict, profiles: dict) -> None:
    actual = {pair_key(e) for e in entries}
    if len(actual) != len(entries) or actual != expected:
        raise ValueError(f"S7 pair coverage mismatch: missing={sorted(expected - actual)[:5]}, extra={sorted(actual - expected)[:5]}")
    for e in entries:
        if (e["tier"] not in _e05.VALID_TIERS or DIRECTIONAL_REASON.search(e["reason_zh"])
                or not bindings_match(e, docs)):
            raise ValueError(f"S7 invalid tier, directional reason or changed binding: {pair_key(e)}")
    report = lint_entries(entries, profiles)
    if report["error_count"]:
        raise ValueError(f"S7 edge lint failed: {report['errors'][:5]}")


def verified_batch(path: Path, batch: dict, plan: dict, docs: dict, profiles: dict) -> list[dict]:
    cached = read(path)
    if (cached["batch_id"] != batch["batch_id"] or cached.get("plan_fingerprint") != plan["plan_fingerprint"]
            or cached.get("pairs") != batch["pairs"]):
        raise ValueError(f"Stale S7 output: {path}")
    entries = cached["entries"]
    verify_new_entries(entries, expected_batch_pairs(batch), docs, profiles)
    return entries


def batch_ready(path: Path, batch: dict, plan: dict, docs: dict, profiles: dict) -> bool:
    try:
        verified_batch(path, batch, plan, docs, profiles)
    except (FileNotFoundError, ValueError, KeyError, TypeError) as exc:
        if path.is_file():
            print(f"[STALE] {batch['batch_id']}: {exc}", flush=True)
        return False
    return True


def select_batches(manifest: list[dict], names: list[str] | None) -> list[dict]:
    if names is None:
        return manifest
    requested = {part.strip() for name in names for part in name.split(",")}
    unknown = requested - {b["batch_id"] for b in manifest}
    if unknown:
        raise ValueError(f"Unknown S7 batch IDs: {', '.join(repr(item) for item in sorted(unknown))}")
    return [b for b in manifest if b["batch_id"] in requested]


async def run_web_batches(todo: list[dict], docs_by_key: dict, profiles: dict, plan: dict, run_dir: Path) -> int:
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client

    mcp_root, mcp_python = resolve_mcp_runtime()
    broot = run_dir / "neon_batches"
    env = mcp_stdio_env(GEMINI_MCP_WORKERS="1", GEMINI_MCP_MIN_INTERVAL="9.0")
    params = StdioServerParameters(
        command=str(mcp_python),
        args=["-m", "gemini_web_mcp", "serve"],
        cwd=str(mcp_root),
        env=env,
    )

    failed = 0
    t_all = time.monotonic()
    async with stdio_client(params) as (reader, writer):
        async with ClientSession(reader, writer) as session:
            await session.initialize()
            m_data = _e05.parse_tool_json(await session.call_tool("gemini_list_task_models", {"refresh": False}))
            if is_blocked(m_data):
                return 10
            if not m_data.get("usable") or not any(
                model.get("name") == plan["model"] and model.get("available") is not False
                for model in (m_data.get("models") or []) if isinstance(model, dict)
            ):
                print(f"Unavailable Gemini task model: {plan['model']}", flush=True)
                return 3

            for idx, b in enumerate(todo, 1):
                bid = b["batch_id"]
                bdir = broot / bid
                prompt = _e05.build_prompt(b, "global_2160_backfill") + (
                "\nS7 的 reason_zh 必须方向中性，避免本题、候选题、源题、目标题、"
                "前者、后者、A题、B题、甲题和乙题。"
            )
                print(f"\n[{idx}/{len(todo)}] START {bid} | pairs={b['pair_count']} imgs={b['n_images']}", flush=True)
                ok = False
                for attempt in range(1, 5):
                    pending = bdir / "pending_task.json"
                    if pending.exists():
                        data = read(pending)
                        if data.get("plan_fingerprint") != plan["plan_fingerprint"] or data.get("pairs") != b["pairs"]:
                            data = {}
                    else:
                        data = {}
                    if not data:
                        res = await session.call_tool(
                            "gemini_run_task",
                            {"prompt": prompt, "model": plan["model"], "files": b["upload_files"], "wait_seconds": 90},
                        )
                        data = _e05.parse_tool_json(res)
                        if data.get("task_id") and data.get("status") in ("queued", "running"):
                            write(pending, {**data, "plan_fingerprint": plan["plan_fingerprint"], "pairs": b["pairs"]})
                    tid = data.get("task_id")
                    while not is_blocked(data) and data.get("status") in ("queued", "running"):
                        poll = await session.call_tool("gemini_task_result", {"task_id": tid, "wait_seconds": 90})
                        data = _e05.parse_tool_json(poll)
                    write(bdir / f"raw_attempt_{attempt}.json", data)
                    pending.unlink(missing_ok=True)
                    if is_blocked(data):
                        print(f"HARD STOP: blocked=true on {bid}", flush=True)
                        return 10
                    if data.get("status") != "succeeded":
                        await asyncio.sleep(10)
                        continue
                    try:
                        parsed = _e05.extract_json_payload(data.get("text") or "")
                        if parsed.get("batch_id") != bid:
                            raise ValueError(f"Unexpected S7 batch_id: {parsed.get('batch_id')!r}")
                        entries = _e05.hydrate_edge_batch(b, parsed, docs_by_key, profiles)
                        for entry in entries:
                            entry["judged_at"] = date.today().isoformat()
                        verify_new_entries(entries, expected_batch_pairs(b), docs_by_key, profiles)
                        val = _e05.validate_edge_batch(entries, bdir / "_tmp_validate.json")
                    except Exception as exc:
                        print(f"  [{bid} a{attempt}] error: {exc}", flush=True)
                        write(bdir / f"invalid_attempt_{attempt}.json", {"error": str(exc), "raw_text": data.get("text")})
                        continue
                    tiers = dict(Counter(e["tier"] for e in entries))
                    write(bdir / "output.json", {
                    "batch_id": bid, "plan_fingerprint": plan["plan_fingerprint"], "pairs": b["pairs"],
                    "entries": entries, "tiers": tiers, "native_validate": val, "task_id": tid,
                })
                    print(f"  [{bid}] DONE directed={len(entries)} tiers={tiers}", flush=True)
                    ok = True
                    break
                if not ok:
                    failed += 1
    print(f"\nGlobal backfill web batches finished in {(time.monotonic()-t_all)/60:.1f} min: failed={failed}", flush=True)
    return 0 if failed == 0 else 2


def publish_global_backfill(manifest, docs, profiles, missing, plan, run_dir, formal_before, external_mirrored=None) -> dict:
    broot = run_dir / "neon_batches"
    with lock(WORK / ".merge.lock"):
        require_current_snapshot(plan)
        current_profiles, _ = require_complete_profiles()
        if current_profiles != profiles:
            raise ValueError("S7 profiles changed after planning")
        require_formal_snapshot(formal_before)
        existing = read(SNAPSHOT_PATHS["edges_sha256"])["entries"]
        previous = {edge_key(e): e for e in existing}
        if len(previous) != len(existing) or missing.intersection(map(pair_key, existing)):
            raise ValueError("S7 original edges have duplicate identities or overlap the missing set")

        mirror_file = read(broot / "mirrored_edges.json")
        if mirror_file.get("plan_fingerprint") != plan["plan_fingerprint"]:
            raise ValueError("Stale S7 mirror data")
        reverse_by_pair = {}
        for edge in existing:
            reverse_by_pair.setdefault(pair_key(edge), []).append(edge)
        ext_by_pair = {}
        if external_mirrored is not None:
            for item in (read(external_mirrored).get("entries") or []):
                ext_by_pair[(item["source_key"], item["target_key"])] = item
        new_edges = list(mirror_file["entries"])
        for e in new_edges:
            reverse = reverse_by_pair.get(pair_key(e)[::-1], [])
            recomputed = mirror_edge(reverse[0], docs, profiles) if len(reverse) == 1 else None
            if recomputed is None and len(reverse) == 1 and pair_key(e) in ext_by_pair:
                recomputed = hydrate_external_mirror(ext_by_pair[pair_key(e)], reverse[0], docs, profiles)
            if recomputed is None or {**recomputed, "judged_at": e["judged_at"]} != e:
                raise ValueError(f"Invalid S7 mirror: {pair_key(e)}")
        for b in manifest:
            new_edges.extend(verified_batch(broot / b["batch_id"] / "output.json", b, plan, docs, profiles))
        verify_new_entries(new_edges, missing, docs, profiles)
        combined = payload(existing + new_edges, edges=True)
        expected = {edge_key(e): e for e in combined["entries"]}
        if (len(expected) != len(combined["entries"])
                or any(expected.get(k) != e for k, e in previous.items())):
            raise ValueError("S7 publication would change existing edge records")

        lrep = lint_entries(combined["entries"], profiles)
        write(run_dir / "global_edge_lint.json", lrep)
        if lrep["error_count"]:
            raise ValueError(f"Global edge lint errors: {lrep['errors'][:5]}")
        pending_p = run_dir / "pending_global_edges.json"
        write(pending_p, combined)
        checkpoint(WS)
        val = native("edges-validate", WS, "--sidecar", pending_p)
        imps = import_twice(WS, "edges-import", pending_p)
        actual = native_file("edges-export", WS, run_dir / "global_edges_roundtrip.json")["entries"]
        if len(actual) != len(expected) or {edge_key(e): e for e in actual} != expected:
            raise ValueError("Global round-trip mismatch")
        formal_after = require_formal_snapshot(formal_before)
        require_current_snapshot(plan)

        commit = {
            **plan,
            "profiles": len(profiles),
            "prior_edges": len(existing),
            "backfill_edges": len(new_edges),
            "total_edges": len(actual),
            "tiers": lrep["tiers"],
            "lint_errors": lrep["error_count"],
            "lint_warnings": lrep["warning_types"],
            "validation": {"validate": val, "imports": imps},
            "formal_db_untouched": True,
            "formal_db_snapshot": {"before": formal_before, "after_roundtrip": formal_after},
        }
        write(GLOBAL_DIR / "backfill_edges.json", payload(new_edges, edges=True))
        write(SNAPSHOT_PATHS["edges_sha256"], combined)
        write(GLOBAL_DIR / "global_commit.json", commit)
        return commit


def positive_int(value: str) -> int:
    n = int(value)
    if n <= 0:
        raise argparse.ArgumentTypeError("must be positive")
    return n


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--model", default="gemini-neon-task")
    ap.add_argument("--pair-limit", type=positive_int, default=50)
    ap.add_argument("--batches", nargs="+")
    ap.add_argument("--external-mirrored", type=Path)
    ap.add_argument("--force", action="store_true")
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--pack-only", action="store_true")
    mode.add_argument("--no-publish", action="store_true")
    mode.add_argument("--publish", action="store_true")
    args = ap.parse_args()

    formal_before = formal_snapshot()
    plan = input_plan(args.model, args.pair_limit, external_mirrored=args.external_mirrored)
    # Distinct snapshots never share batches. Serialize writers to the same plan.
    run_dir = GLOBAL_DIR / "plans" / plan["plan_fingerprint"]
    run_dir.mkdir(parents=True, exist_ok=True)
    with lock(run_dir / ".plan.lock"):
        summary, manifest, docs, profiles, missing = build_backfill_plan(plan, run_dir, external_mirrored=args.external_mirrored)
        try:
            selected = select_batches(manifest, args.batches)
        except ValueError as exc:
            ap.error(str(exc))
        print("Global backfill plan:", json.dumps(summary, ensure_ascii=False), flush=True)
        if args.pack_only:
            return

        broot = run_dir / "neon_batches"
        todo = [
            b for b in selected if args.force or not batch_ready(
                broot / b["batch_id"] / "output.json", b, plan, docs, profiles
            )
        ]
        if todo:
            if importlib.util.find_spec("mcp") is None:
                _, mcp_python = resolve_mcp_runtime()
                if Path(sys.executable).resolve() == mcp_python.resolve():
                    raise RuntimeError("mcp dependency unavailable")
            else:
                with lock(GEMINI_LOCK):
                    rc = asyncio.run(run_web_batches(todo, docs, profiles, plan, run_dir))
                if rc != 0:
                    sys.exit(rc)
                todo = []
        if not todo:
            ready = all(batch_ready(broot / b["batch_id"] / "output.json", b, plan, docs, profiles)
                        for b in manifest)
            if not ready and (args.publish or args.batches is None):
                raise ValueError("S7 cannot publish because one or more planned batches are incomplete")
            if ready and not args.no_publish:
                commit = publish_global_backfill(manifest, docs, profiles, missing, plan, run_dir, formal_before, external_mirrored=args.external_mirrored)
                print("GLOBAL COMMIT:", json.dumps(commit, ensure_ascii=False), flush=True)
            else:
                print("S7 batches retained in plan directory. Publication skipped.", flush=True)
            return

    # Release the plan lock before handing execution to the MCP interpreter.
    _, mcp_python = resolve_mcp_runtime()
    if not mcp_python.is_file():
        raise RuntimeError(f"Configured GEMINI_WEB_MCP_PYTHON not found: {mcp_python}")
    sys.exit(subprocess.call([str(mcp_python), "-B", "-X", "utf8", __file__, *sys.argv[1:]]))


if __name__ == "__main__":
    main()
