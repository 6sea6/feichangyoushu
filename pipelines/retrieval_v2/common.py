"""Shared paths, atomic local artifacts, and native retrieval commands."""
import argparse
from contextlib import contextmanager, closing
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import tempfile
import time

PIPE = Path(__file__).resolve().parent
PROJECT = PIPE.parents[1]
ROOT = Path(os.environ.get("RETRIEVAL_V2_ROOT") or (PROJECT / "qa/v2_full_2160")).resolve()
WORK = ROOT / "work"
TMP = WORK / "tmp"
RO = WORK / "ro_ws"
WS = WORK / "ws_current"
MERGED = ROOT / "merged"
GEMINI_LOCK = PROJECT / ".build/.gemini_web.lock"
_DEV_EXE = PROJECT / "dev-runtime/feichang-math.exe"
_CARGO_EXE = PROJECT / ".build/cargo-gnu/debug/feichang-math.exe"
EXE = _DEV_EXE if _DEV_EXE.is_file() else _CARGO_EXE
SVG = _CARGO_EXE.parent / "examples/svg_previews.exe"
WAVES = dict(w1_ch15_ch17=126, w2_ch20_ch21=204, w3_ch14=197, w4_weekend=260,
             w5_ch16=356, w6_ch18=299, w7_ch19=226)
BINDINGS = ("expected_revision", "content_digest", "asset_hashes", "answer_digest")


@dataclass(frozen=True)
class RuntimeContext:
    """Explicit runtime configuration for isolated package runs (no hidden globals)."""

    mode: str  # "package" | "edges-only" | "legacy"
    batch_dir: Path
    tmp_dir: Path
    exe: Path
    ws: Path | None = None
    b0: Path | None = None
    renderer: Path | None = None


def init_runtime(tmp_dir: Path | None = None) -> Path:
    """Explicitly prepare temporary directory & env vars without import-time side effects."""
    target = Path(tmp_dir).resolve() if tmp_dir is not None else TMP
    target.mkdir(parents=True, exist_ok=True)
    for key in ("TMP", "TEMP", "TMPDIR", "SQLITE_TMPDIR"):
        os.environ[key] = str(target)
    tempfile.tempdir = str(target)
    return target


def init_legacy_runtime() -> Path:
    """Initialize legacy 2160-wave workspace temp layout on demand."""
    return init_runtime(TMP)


def _effective_tmp(tmp_dir: Path | None) -> Path:
    if tmp_dir is not None:
        p = Path(tmp_dir).resolve()
        p.mkdir(parents=True, exist_ok=True)
        return p
    return init_legacy_runtime()


def read(path):
    return json.loads(Path(path).read_text(encoding="utf-8-sig"))


def write(path, value):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(path.suffix + f".{os.getpid()}.tmp")
    raw = json.dumps(value, ensure_ascii=False, indent=2).encode("utf-8")
    with tmp.open("wb") as handle:
        handle.write(raw)
        handle.flush()
        os.fsync(handle.fileno())
    tmp.replace(path)


def payload(entries, edges=False, version=None):
    default_ver = 1 if edges else 2
    return dict(format="math-bank-edges" if edges else "math-bank-retrieval",
                version=default_ver if version is None else int(version), entries=entries)


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def _native(cmd, ws, *args, exe=None, env=None):
    binary = Path(exe) if exe is not None else EXE
    result = subprocess.run(
        [str(binary), "retrieval", cmd, "--data-dir", str(ws), *[str(a) for a in args]],
        capture_output=True,
        text=True,
        encoding="utf8",
        env=env,
    )
    if result.returncode:
        raise ValueError(f"{cmd}: {result.stderr or result.stdout}")
    try:
        report = json.loads(result.stdout)
    except ValueError:
        report = {"stdout": result.stdout}
    if "validate" in cmd and report.get("valid") is not True:
        raise ValueError(report)
    return report


def native(cmd, ws, *args, exe=None, tmp_dir=None, env=None):
    """The parser limits complete files to 16 MiB for profiles and 32 MiB for edges."""
    if "--sidecar" not in args:
        return _native(cmd, ws, *args, exe=exe, env=env)
    path = Path(args[args.index("--sidecar") + 1])
    limit = (32 if cmd.startswith("edges-") else 16) * 1024 * 1024
    if path.stat().st_size <= limit:
        return _native(cmd, ws, *args, exe=exe, env=env)
    return split_native(cmd, ws, path, limit, exe=exe, tmp_dir=tmp_dir, env=env)


def split_native(cmd, ws, path, limit, *, exe=None, tmp_dir=None, env=None):
    from collections import Counter

    doc = read(path)
    fields = ("source_key", "source_scope", "target_key", "target_scope") if cmd.startswith("edges-") else ("source_key",)
    entries = doc["entries"]
    if len({tuple(e[f] for f in fields) for e in entries}) != len(entries):
        raise ValueError("Duplicate identities across input chunks")
    reports = []
    stage_root = _effective_tmp(tmp_dir)
    with tempfile.TemporaryDirectory(dir=stage_root) as folder:
        target = Path(folder) / "input.json"

        def process(rows):
            target.write_bytes(json.dumps({**doc, "entries": rows}, ensure_ascii=False, separators=(",", ":")).encode("utf8"))
            if target.stat().st_size <= limit:
                reports.append(_native(cmd, ws, "--sidecar", target, exe=exe, env=env))
                return
            mid = len(rows) // 2
            if not mid:
                raise ValueError("Single entry exceeds native parser byte limit")
            process(rows[:mid])
            process(rows[mid:])

        process(entries)
    if cmd.endswith("import"):
        return {key: sum(r[key] for r in reports) for key in ("applied", "unchanged")}
    counts = Counter()
    for r in reports:
        counts.update(r.get("style_warning_counts", {}))
    return dict(
        valid=True,
        source_checked=all(r["source_checked"] for r in reports),
        entries=sum(r["entries"] for r in reports),
        native_chunks=len(reports),
        style_warning_counts=dict(counts),
        style_warnings=[w for r in reports for w in r.get("style_warnings", [])],
    )


def checkpoint(ws):
    ws = Path(ws)
    with closing(sqlite3.connect(ws / "bank.sqlite3")) as db:
        assert db.execute("pragma wal_checkpoint(truncate)").fetchone()[0] == 0
        assert db.execute("pragma journal_mode=delete").fetchone()[0] == "delete"
    for suffix in ("-wal", "-shm"):
        assert not (ws / ("bank.sqlite3" + suffix)).exists()


def native_file(cmd, ws, dest, *args, exe=None, tmp_dir=None, env=None):
    dest = Path(dest)
    dest.parent.mkdir(parents=True, exist_ok=True)
    stage_root = _effective_tmp(tmp_dir)
    with tempfile.TemporaryDirectory(dir=stage_root) as folder:
        tmp = Path(folder) / "result.json"
        native(cmd, ws, *args, "--output", tmp, exe=exe, tmp_dir=stage_root, env=env)
        data = read(tmp)
        tmp.replace(dest)
    return data


def cli():
    parser = argparse.ArgumentParser()
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--wave", choices=WAVES, help="Legacy 2160 upgrade wave name")
    group.add_argument("--batch-dir", type=Path, help="Isolated package batch directory prepared by prepare_package_batch.py")
    return parser


def wave(name):
    assert name in WAVES
    init_legacy_runtime()
    return ROOT / "waves" / name


def resolve_batch_dir(args):
    if getattr(args, "batch_dir", None):
        return Path(args.batch_dir).resolve()
    return wave(args.wave)


def exported(batch_dir=None, *, strict_package=False):
    if batch_dir is not None:
        local = Path(batch_dir) / "exported.json"
        if local.is_file():
            return {e["id"]: e for e in read(local)["entries"]}
        if strict_package:
            raise FileNotFoundError(f"Package batch directory missing exported.json: {local}")
    return {e["id"]: e for e in read(WORK / "exported_1668.json")["entries"]}


def workspace_for(batch_dir=None, *, strict_package=False):
    if batch_dir is not None:
        meta = Path(batch_dir) / "batch_summary.json"
        if meta.is_file():
            ws = read(meta).get("data_dir")
            if ws:
                return Path(ws)
        if strict_package:
            raise FileNotFoundError(f"Package batch directory missing data_dir in batch_summary.json: {meta}")
    return RO


def shards(items, count):
    if count < 1:
        raise ValueError("shard count must be positive")
    return [items[i * len(items) // count : (i + 1) * len(items) // count] for i in range(count)]


def render(paths, folder, *, renderer=None, tmp_dir=None):
    if not paths:
        return
    folder = Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    svg_bin = Path(renderer) if renderer is not None else SVG
    fonts = [Path("C:/Windows/Fonts") / f for f in ("times.ttf", "timesi.ttf", "timesbd.ttf", "simsun.ttc")]
    stage_root = _effective_tmp(tmp_dir)
    with tempfile.TemporaryDirectory(dir=stage_root) as stage:
        staging = Path(stage)
        listing = staging / "svg_list.json"
        write(listing, [str(Path(p)) for p in paths])
        subprocess.run(
            [str(svg_bin), str(listing), str(staging), *[str(f) for f in fonts if f.is_file()]],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        for path in paths:
            name = Path(path).stem + ".png"
            (staging / name).replace(folder / name)


@contextmanager
def lock(path, *, legacy_init=None, metadata=None):
    """Exclusive atomic lock file.

    Legacy scripts (e.g. 01_pack_all_waves.py) acquire GEMINI_LOCK before creating
    historical directories; only that exact implicit call initializes legacy TMP.
    Package code must pass legacy_init=False so no legacy directory is ever created.
    """
    path = Path(path)
    if legacy_init is True or (legacy_init is None and path.resolve() == GEMINI_LOCK.resolve()):
        init_legacy_runtime()
    path.parent.mkdir(parents=True, exist_ok=True)
    payload_info = {
        "pid": os.getpid(),
        "host": socket.gethostname(),
        "started_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }
    if metadata:
        payload_info.update(metadata)
    with path.open("x", encoding="utf-8") as handle:
        handle.write(json.dumps(payload_info, ensure_ascii=False))
        handle.flush()
    try:
        yield
    finally:
        path.unlink(missing_ok=True)
