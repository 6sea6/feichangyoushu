from pathlib import Path
from answers import collect
from common import *


def prepare_groups(
    w: Path,
    needed: list[dict],
    answers_by_id: dict[int, dict],
    exp: dict[int, dict],
    ws: Path,
    *,
    group_size: int = 4,
    strict_package: bool = False,
) -> list[dict]:
    """Prepare per-figure task files, figure_manifest.json, and grouped tasks.json.

    In strict_package mode, group numbering is strictly for display/navigation and
    never invalidates per-figure compilation caches or visual approvals.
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

    all_tasks: list[dict] = []
    for fig in needed:
        qid = int(fig["qid"])
        a = answers_by_id[qid]
        stem = fig["stem"]
        task = {
            **fig,
            "figure_id": fig.get("figure_id") or stem,
            "pages": exp[qid]["pages"],
            "answer_html": a["answer_html"],
            "source_key": a["source_key"],
            "content_digest": exp[qid]["content_digest"],
            "approved_images": [str(ws / "assets" / Path(k).name) for k in exp[qid]["asset_hashes"]],
            "tex_source_path": str((src_dir / f"{stem}.tex").resolve()),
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
    args = ap.parse_args()
    w = resolve_batch_dir(args)
    answers, needed, _ = collect(w)
    assert read(w / "tikz/needed_figures.json") == needed, "Refresh the figure inventory first"
    by_id = {a["qid"]: a for a in answers}
    exp = exported(w)
    ws = workspace_for(w)
    prepare_groups(w, needed, by_id, exp, ws, group_size=args.group_size, strict_package=False)


if __name__ == "__main__":
    main()
