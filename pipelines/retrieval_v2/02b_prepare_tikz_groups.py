from contextlib import closing
import os
from pathlib import Path
import sqlite3
from typing import Any

from answers import collect
from common import *

DEFAULT_ASSET_CATALOG_PATH = Path(r"F:\LAB\AGENT\antigravity\asset_catalog\catalog.sqlite")


def _resolve_catalog_path(asset_catalog: Path | None = None) -> Path:
    if asset_catalog is not None:
        return Path(asset_catalog).resolve()
    override = os.environ.get("MATH_PKG_ASSET_CATALOG", "").strip()
    if override:
        return Path(override).expanduser().resolve()
    return DEFAULT_ASSET_CATALOG_PATH


def _resolve_tex_candidate(raw_path: Any, *, base_dir: Path | None = None) -> str | None:
    if not raw_path or not isinstance(raw_path, str):
        return None
    p = Path(raw_path)
    if not p.is_absolute() and base_dir is not None:
        p = (base_dir / p).resolve()
    else:
        p = p.resolve()
    return str(p) if p.is_file() else None


def _load_assets_json_tex_index(assets_json_paths: list[Path]) -> dict[str, str]:
    """Map approved candidateSha256 (and asset filename) -> existing .tex path from Stage 3 assets.json."""
    by_sha: dict[str, str] = {}
    for ap in assets_json_paths:
        if not ap or not ap.is_file():
            continue
        try:
            doc = read(ap)
        except Exception:
            continue
        if isinstance(doc, list):
            rows = doc
        elif isinstance(doc, dict):
            rows = doc.get("assets") or doc.get("items") or []
        else:
            rows = []
        base_dir = ap.resolve().parent
        for row in rows:
            if not isinstance(row, dict):
                continue
            sha = str(row.get("candidateSha256") or row.get("approvedAssetSha256") or "").strip().lower()
            if not sha or sha in by_sha:
                continue
            tex_resolved = _resolve_tex_candidate(row.get("texSource") or row.get("tex_source_path"), base_dir=base_dir)
            if not tex_resolved and row.get("candidate"):
                cand = _resolve_tex_candidate(row.get("candidate"), base_dir=base_dir)
                if cand:
                    sib = Path(cand).with_suffix(".tex")
                    if sib.is_file():
                        tex_resolved = str(sib.resolve())
            if tex_resolved:
                by_sha[sha] = tex_resolved
    return by_sha


def _lookup_catalog_tex_by_sha(catalog_path: Path, asset_sha256: str) -> str | None:
    """Read-only lookup in asset_catalog/catalog.sqlite by approved_asset_sha256."""
    if not asset_sha256 or not catalog_path.is_file():
        return None
    try:
        uri = catalog_path.resolve().as_uri() + "?mode=ro"
        with closing(sqlite3.connect(uri, uri=True, timeout=2.0)) as db:
            db.execute("PRAGMA query_only = ON")
            row = db.execute(
                "SELECT tex_source_path FROM assets "
                "WHERE approved_asset_sha256 = ? AND tex_source_path IS NOT NULL AND tex_source_path != '' "
                "ORDER BY updated_at DESC LIMIT 1",
                (asset_sha256.lower(),),
            ).fetchone()
            if row and row[0]:
                return _resolve_tex_candidate(str(row[0]))
    except Exception:
        return None
    return None


def resolve_base_tex_paths(
    *,
    asset_hashes: dict[str, str],
    assets_json_index: dict[str, str] | None = None,
    asset_catalog_path: Path | None = None,
) -> list[str]:
    """Resolve Stage 3 .tex source paths for a question's approved assets (assets.json first, then catalog.sqlite)."""
    if not asset_hashes:
        return []
    idx = assets_json_index or {}
    cat_path = _resolve_catalog_path(asset_catalog_path)
    out: list[str] = []
    seen: set[str] = set()
    for _rel, raw_sha in asset_hashes.items():
        sha = str(raw_sha or "").strip().lower()
        if not sha:
            continue
        hit = idx.get(sha)
        if not hit:
            hit = _lookup_catalog_tex_by_sha(cat_path, sha)
        if hit and hit not in seen:
            seen.add(hit)
            out.append(hit)
    return out


def prepare_groups(
    w: Path,
    needed: list[dict],
    answers_by_id: dict[int, dict],
    exp: dict[int, dict],
    ws: Path,
    *,
    group_size: int = 4,
    strict_package: bool = False,
    assets_json: Path | None = None,
    asset_catalog: Path | None = None,
) -> list[dict]:
    """Prepare per-figure task files, figure_manifest.json, and grouped tasks.json.

    In strict_package mode, group numbering is strictly for display/navigation and
    never invalidates per-figure compilation caches or visual approvals.
    Resolves Stage 3 `texSource` from `assets.json` or `asset_catalog/catalog.sqlite`
    by `asset_sha256` into `base_tex_path` for Stage 6 auxiliary-line authoring.
    """
    w = Path(w).resolve()
    ws = Path(ws).resolve()
    tikz_dir = w / "tikz"
    tikz_dir.mkdir(parents=True, exist_ok=True)
    src_dir = tikz_dir / "src"
    src_dir.mkdir(parents=True, exist_ok=True)
    tasks_dir = tikz_dir / "tasks"
    tasks_dir.mkdir(parents=True, exist_ok=True)

    if not needed:
        if strict_package:
            write(tikz_dir / "figure_manifest.json", {"schema_version": 1, "figures": []})
        return []

    probe_assets_paths: list[Path] = []
    if assets_json is not None:
        probe_assets_paths.append(Path(assets_json).resolve())
    else:
        for cand in (
            w / "assets.json",
            w.parent / "work/assets.json",
            w.parent / "assets.json",
            ws / "assets.json",
        ):
            if cand.is_file():
                probe_assets_paths.append(cand.resolve())
    assets_tex_index = _load_assets_json_tex_index(probe_assets_paths)
    catalog_path = _resolve_catalog_path(asset_catalog)

    all_tasks: list[dict] = []
    for fig in needed:
        qid = int(fig["qid"])
        a = answers_by_id[qid]
        stem = fig["stem"]
        asset_hashes = exp[qid].get("asset_hashes") or {}
        base_tex_paths = resolve_base_tex_paths(
            asset_hashes=asset_hashes,
            assets_json_index=assets_tex_index,
            asset_catalog_path=catalog_path,
        )
        task = {
            **fig,
            "figure_id": fig.get("figure_id") or stem,
            "pages": exp[qid]["pages"],
            "answer_html": a["answer_html"],
            "source_key": a["source_key"],
            "content_digest": exp[qid]["content_digest"],
            "approved_images": [str(ws / "assets" / Path(k).name) for k in asset_hashes],
            "tex_source_path": str((src_dir / f"{stem}.tex").resolve()),
            "base_tex_path": base_tex_paths[0] if base_tex_paths else None,
            "base_tex_paths": base_tex_paths,
        }
        all_tasks.append(task)
        if strict_package:
            write(tasks_dir / f"{stem}.json", task)

    if strict_package:
        write(
            tikz_dir / "figure_manifest.json",
            {
                "schema_version": 1,
                "figure_count": len(all_tasks),
                "figures": all_tasks,
            },
        )

    low, high = (len(all_tasks) + 4) // 5, len(all_tasks) // 4
    groups = (
        min(high, max(low, round(len(all_tasks) / group_size)))
        if high >= low
        else (len(all_tasks) + group_size - 1) // group_size
    )
    groups = max(1, groups)
    for i, group in enumerate(shards(all_tasks, groups), 1):
        out = tikz_dir / f"g{i}" / "tasks.json"
        if not strict_package and (out.parent / "rendered/compile-report.json").exists() and read(out) != group:
            raise ValueError(f"Existing rendered group conflicts with updated tasks: {out}")
        write(out, group)
    return all_tasks


def main():
    ap = cli()
    ap.add_argument("--group-size", type=int, choices=(4, 5), default=4)
    ap.add_argument("--assets-json", type=Path, help="Optional Stage 3 assets.json for base_tex_path resolution")
    ap.add_argument("--asset-catalog", type=Path, help="Optional cross-package asset_catalog SQLite path")
    args = ap.parse_args()
    w = resolve_batch_dir(args)
    answers, needed, _ = collect(w)
    assert read(w / "tikz/needed_figures.json") == needed, "Refresh the figure inventory first"
    by_id = {a["qid"]: a for a in answers}
    exp = exported(w)
    ws = workspace_for(w)
    prepare_groups(
        w,
        needed,
        by_id,
        exp,
        ws,
        group_size=args.group_size,
        strict_package=False,
        assets_json=args.assets_json,
        asset_catalog=args.asset_catalog,
    )


if __name__ == "__main__":
    main()
