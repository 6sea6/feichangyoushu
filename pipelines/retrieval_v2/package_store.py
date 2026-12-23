"""Isolated workspace cloning, native CLI wrappers, EXE probing, and read-only SQLite store readers.

Zero dependency on historical 2160-wave paths or Web Gemini MCP modules.
"""
from __future__ import annotations

from collections import Counter
from contextlib import closing
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import stat
import subprocess
import tempfile
import time
from typing import Any

from common import (
    BINDINGS,
    PIPE,
    PROJECT,
    RuntimeContext,
    checkpoint,
    digest,
    native,
    native_file,
    payload,
    read,
    write,
)

DEFAULT_BASE_DATA_DIR = PROJECT / "dev-runtime/test-data/workspace"
CLONE_MARKER_NAME = ".package_v2_clone_marker.json"
MAX_DRAFT_DECOMPRESS_BYTES = 16 * 1024 * 1024
UTF16_CMD_BUDGET = 24_000
EXPORT_MAX_IDS_PER_CHUNK = 1_000
INSPECT_MAX_IDS_PER_CHUNK = 128

CURRICULUM_SEED_PATH = PROJECT / "content/curriculum.pep-supplied-6vol.seed.json"
MODELS_SEED_PATH = PROJECT / "content/retrieval.models.seed.json"
ANCHORS_SEED_PATH = PROJECT / "content/retrieval.anchors.seed.json"

CORE_FRESHNESS_INPUTS = (
    PROJECT / "Cargo.lock",
    PROJECT / "crates/core/src/retrieval.rs",
    PROJECT / "crates/core/src/retrieval",
    PROJECT / "crates/core/src/course_import.rs",
    PROJECT / "crates/core/src/course_merge.rs",
    PROJECT / "crates/core/src/course_validation.rs",
    PROJECT / "crates/core/src/curriculum.rs",
    PROJECT / "crates/desktop/src/course_cli.rs",
    PROJECT / "crates/desktop/src/retrieval_cli.rs",
    CURRICULUM_SEED_PATH,
    MODELS_SEED_PATH,
    ANCHORS_SEED_PATH,
)

PRINT_FRESHNESS_INPUTS = (
    PROJECT / "crates/core/src/print_rules",
    PROJECT / "crates/desktop/src/export_service.rs",
    PROJECT / "crates/render/src",
)


class StoreError(RuntimeError):
    """Raised on workspace safety, integrity, or contract failures."""

    def __init__(self, message: str, *, exit_code: int = 1, details: dict[str, Any] | None = None):
        super().__init__(message)
        self.exit_code = exit_code
        self.details = details or {}


def _is_reparse_point(path: Path) -> bool:
    try:
        st = os.lstat(path)
    except OSError:
        return False
    if stat.S_ISLNK(st.st_mode):
        return True
    attrs = getattr(st, "st_file_attributes", 0)
    return bool(attrs & 0x0400)  # FILE_ATTRIBUTE_REPARSE_POINT on Windows


def _norm_case(path: Path) -> str:
    return os.path.normcase(os.path.realpath(str(path)))


def assert_isolated_paths(base_data_dir: Path, batch_dir: Path) -> tuple[Path, Path]:
    """Ensure base_data_dir exists and batch_dir never overlaps or aliases it."""
    raw_base = Path(base_data_dir)
    raw_batch = Path(batch_dir)
    if not raw_base.is_dir() or not (raw_base / "bank.sqlite3").is_file():
        raise StoreError(f"Base data directory invalid or missing bank.sqlite3: {raw_base}", exit_code=1)

    for probe in (raw_base, raw_base / "bank.sqlite3"):
        if _is_reparse_point(probe):
            raise StoreError(f"Refusing reparse point/symlink as protected base path: {probe}", exit_code=1)

    # Reject reparse points on any existing component of batch_dir up to drive root.
    cur = raw_batch
    while True:
        if cur.exists() and _is_reparse_point(cur):
            raise StoreError(f"Refusing reparse point/junction in batch_dir: {cur}", exit_code=1)
        if cur.parent == cur:
            break
        cur = cur.parent

    base_real = Path(os.path.realpath(str(raw_base)))
    batch_real = Path(os.path.realpath(str(raw_batch)))
    nb = _norm_case(base_real)
    nd = _norm_case(batch_real)

    if nb == nd or nd.startswith(nb + os.sep) or nb.startswith(nd + os.sep):
        raise StoreError(
            f"batch_dir ({batch_real}) must be strictly isolated from base_data_dir ({base_real})",
            exit_code=1,
        )

    batch_db = batch_real / "bank.sqlite3"
    if batch_db.exists() and os.path.samefile(base_real / "bank.sqlite3", batch_db):
        raise StoreError("batch_dir bank.sqlite3 hard-links or aliases base_data_dir bank.sqlite3", exit_code=1)

    return base_real, batch_real


def _file_fingerprint(path: Path) -> dict[str, Any] | None:
    try:
        before = os.stat(path)
    except FileNotFoundError:
        return None
    sha = digest(path)
    after = os.stat(path)
    if before.st_size != after.st_size or before.st_mtime_ns != after.st_mtime_ns or before.st_ino != after.st_ino:
        raise StoreError(f"Protected file mutated during hashing: {path}", exit_code=1)
    return {
        "path": str(path),
        "size": after.st_size,
        "mtime_ns": after.st_mtime_ns,
        "ino": after.st_ino,
        "dev": after.st_dev,
        "sha256": sha,
    }


def _dir_inventory_digest(folder: Path) -> dict[str, Any]:
    if not folder.is_dir():
        return {"exists": False, "count": 0, "total_bytes": 0, "manifest_sha256": ""}
    rows: list[tuple[str, int, int]] = []
    total_bytes = 0
    for root, dirs, files in os.walk(folder):
        dirs.sort()
        files.sort()
        for name in files:
            p = Path(root) / name
            if _is_reparse_point(p):
                raise StoreError(f"Refusing reparse point inside asset directory: {p}", exit_code=1)
            rel = p.relative_to(folder).as_posix()
            st = p.stat()
            total_bytes += st.st_size
            rows.append((rel, st.st_size, st.st_mtime_ns))
    h = hashlib.sha256(json.dumps(rows, ensure_ascii=False).encode("utf-8")).hexdigest()
    return {"exists": True, "count": len(rows), "total_bytes": total_bytes, "manifest_sha256": h}


def snapshot_source_dir(base_data_dir: Path) -> dict[str, Any]:
    """Capture immutable-check fingerprint of base_data_dir without opening SQLite read-write."""
    base = Path(os.path.realpath(str(base_data_dir)))
    db = base / "bank.sqlite3"
    if not db.is_file():
        raise StoreError(f"Missing bank.sqlite3 in base_data_dir: {base}", exit_code=1)
    return {
        "base_data_dir": str(base),
        "bank": _file_fingerprint(db),
        "wal": _file_fingerprint(base / "bank.sqlite3-wal"),
        "shm": _file_fingerprint(base / "bank.sqlite3-shm"),
        "journal": _file_fingerprint(base / "bank.sqlite3-journal"),
        "assets": _dir_inventory_digest(base / "assets"),
        "originals": _dir_inventory_digest(base / "originals"),
    }


def verify_source_unchanged(expected_snapshot: dict[str, Any]) -> dict[str, Any]:
    """Verify protected base_data_dir has zero mutation compared to expected_snapshot."""
    base = Path(expected_snapshot["base_data_dir"])
    current = snapshot_source_dir(base)
    mismatches: list[str] = []
    for key in ("bank", "wal", "shm", "journal"):
        a = expected_snapshot.get(key)
        b = current.get(key)
        if (a is None) != (b is None):
            mismatches.append(f"{key}: existence changed")
        elif a is not None and b is not None:
            if a["sha256"] != b["sha256"] or a["size"] != b["size"]:
                mismatches.append(f"{key}: sha256/size changed")
    for key in ("assets", "originals"):
        if expected_snapshot.get(key) != current.get(key):
            mismatches.append(f"{key}: directory inventory changed")
    if mismatches:
        raise StoreError(
            f"Protected base_data_dir changed during run: {', '.join(mismatches)}",
            exit_code=1,
            details={"mismatches": mismatches},
        )
    return current


def _copy_tree_physical(src: Path, dst: Path) -> dict[str, Any]:
    """Physically copy directory tree with file-size & SHA-256 verification (no hard links)."""
    if not src.is_dir():
        dst.mkdir(parents=True, exist_ok=True)
        return {"count": 0, "total_bytes": 0, "files": {}}
    dst.mkdir(parents=True, exist_ok=True)
    files_sha: dict[str, str] = {}
    total_bytes = 0
    for root, dirs, files in os.walk(src):
        dirs.sort()
        files.sort()
        for name in files:
            sp = Path(root) / name
            if _is_reparse_point(sp):
                raise StoreError(f"Refusing reparse point during clone copy: {sp}", exit_code=1)
            rel = sp.relative_to(src).as_posix()
            dp = dst / rel
            dp.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(sp, dp)
            if os.path.samefile(sp, dp):
                raise StoreError(f"Clone copy aliased source file: {dp}", exit_code=1)
            s_sha = digest(sp)
            d_sha = digest(dp)
            if s_sha != d_sha:
                raise StoreError(f"Asset copy checksum mismatch for {rel}", exit_code=1)
            total_bytes += dp.stat().st_size
            files_sha[rel] = d_sha
    return {"count": len(files_sha), "total_bytes": total_bytes, "files": files_sha}


def _backup_sqlite_safely(base_data_dir: Path, dst_db: Path, tmp_dir: Path, source_snap: dict[str, Any]) -> None:
    """Safely produce a clean standalone DELETE-mode SQLite copy of base_data_dir/bank.sqlite3."""
    src_db = base_data_dir / "bank.sqlite3"
    has_wal = source_snap["wal"] is not None
    has_journal = source_snap["journal"] is not None
    dst_db.parent.mkdir(parents=True, exist_ok=True)
    partial = dst_db.with_suffix(".sqlite3.partial")
    partial.unlink(missing_ok=True)

    if not has_wal and not has_journal:
        src_uri = src_db.resolve().as_uri() + "?mode=ro&immutable=1"
        with closing(sqlite3.connect(src_uri, uri=True)) as src_conn:
            src_conn.execute("PRAGMA query_only=ON")
            src_conn.execute("PRAGMA temp_store=MEMORY")
            with closing(sqlite3.connect(partial)) as dst_conn:
                src_conn.backup(dst_conn)
    else:
        # Never open a WAL-bearing source DB with immutable=1 (would miss WAL) or read-write (would create shm).
        # Copy the coherent file group into tmp_dir, verify source remained static, then recover in tmp_dir.
        with tempfile.TemporaryDirectory(dir=tmp_dir) as stage:
            stage_dir = Path(stage)
            shutil.copy2(src_db, stage_dir / "bank.sqlite3")
            if has_wal:
                shutil.copy2(base_data_dir / "bank.sqlite3-wal", stage_dir / "bank.sqlite3-wal")
            if has_journal:
                shutil.copy2(base_data_dir / "bank.sqlite3-journal", stage_dir / "bank.sqlite3-journal")
            # Confirm the live source did not change while copying the group.
            verify_source_unchanged(source_snap)
            with closing(sqlite3.connect(stage_dir / "bank.sqlite3")) as rec_conn:
                rec_conn.execute("PRAGMA wal_checkpoint(TRUNCATE)")
                rec_conn.execute("PRAGMA journal_mode=DELETE")
                with closing(sqlite3.connect(partial)) as dst_conn:
                    rec_conn.backup(dst_conn)

    # Validate cloned DB integrity exclusively on the clone.
    with closing(sqlite3.connect(partial)) as chk:
        chk.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        chk.execute("PRAGMA journal_mode=DELETE")
        qc = chk.execute("PRAGMA quick_check").fetchall()
        if qc != [("ok",)]:
            raise StoreError(f"Cloned SQLite failed quick_check: {qc}", exit_code=1)
        fk = chk.execute("PRAGMA foreign_key_check").fetchall()
        if fk:
            raise StoreError(f"Cloned SQLite failed foreign_key_check ({len(fk)} rows)", exit_code=1)

    for suffix in ("-wal", "-shm", "-journal"):
        Path(str(partial) + suffix).unlink(missing_ok=True)
    partial.replace(dst_db)


def clone_workspace_to_b0_and_w(
    *,
    base_data_dir: Path,
    batch_dir: Path,
    tmp_dir: Path,
    run_id: str,
    copy_originals: bool = True,
) -> dict[str, Any]:
    """Create frozen baseline B0 and marked writable clone W under batch_dir/workspaces/."""
    base_real, batch_real = assert_isolated_paths(base_data_dir, batch_dir)
    source_snap = snapshot_source_dir(base_real)

    ws_root = batch_real / "workspaces"
    b0 = ws_root / "B0"
    w = ws_root / "W"
    if b0.exists() or w.exists():
        raise StoreError(f"Clone workspaces already exist in {ws_root}; use a fresh --batch-dir", exit_code=1)
    b0.mkdir(parents=True, exist_ok=True)
    w.mkdir(parents=True, exist_ok=True)

    _backup_sqlite_safely(base_real, b0 / "bank.sqlite3", tmp_dir, source_snap)
    assets_b0 = _copy_tree_physical(base_real / "assets", b0 / "assets")
    originals_b0 = (
        _copy_tree_physical(base_real / "originals", b0 / "originals")
        if copy_originals and (base_real / "originals").is_dir()
        else {"count": 0, "total_bytes": 0, "files": {}}
    )

    # Verify table counts & key sets match source (only reading source if no WAL/journal).
    b0_stats = inspect_db_counts(b0 / "bank.sqlite3")
    if source_snap["wal"] is None and source_snap["journal"] is None:
        src_stats = inspect_db_counts(base_real / "bank.sqlite3", immutable=True)
        if b0_stats["table_counts"] != src_stats["table_counts"] or b0_stats["question_keys_sha256"] != src_stats["question_keys_sha256"]:
            raise StoreError("B0 clone table counts or source_key set diverged from base_data_dir", exit_code=1)

    # Materialize writable W from verified B0 (strictly physical copies, never linked to base or B0).
    shutil.copy2(b0 / "bank.sqlite3", w / "bank.sqlite3")
    if digest(b0 / "bank.sqlite3") != digest(w / "bank.sqlite3"):
        raise StoreError("W bank.sqlite3 copy mismatch against B0", exit_code=1)
    _copy_tree_physical(b0 / "assets", w / "assets")
    if (b0 / "originals").is_dir():
        _copy_tree_physical(b0 / "originals", w / "originals")

    b0_sha = digest(b0 / "bank.sqlite3")
    marker = {
        "schema_version": 1,
        "run_id": run_id,
        "batch_dir": str(batch_real),
        "base_data_dir": str(base_real),
        "b0_bank_sha256": b0_sha,
        "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }
    write(w / CLONE_MARKER_NAME, marker)

    # Post-clone source immutability check.
    verify_source_unchanged(source_snap)
    return {
        "base_data_dir": str(base_real),
        "b0": str(b0),
        "w": str(w),
        "b0_bank_sha256": b0_sha,
        "b0_stats": b0_stats,
        "assets_count": assets_b0["count"],
        "assets_bytes": assets_b0["total_bytes"],
        "originals_count": originals_b0["count"],
        "source_snapshot": source_snap,
        "clone_marker": marker,
    }


def assert_marked_writable_ws(ws: Path, expected_run_id: str | None = None, base_data_dir: Path | None = None) -> dict[str, Any]:
    """Verify ws is an authorized marked clone W and NEVER aliases base_data_dir."""
    ws_real = Path(os.path.realpath(str(ws)))
    marker_path = ws_real / CLONE_MARKER_NAME
    if not marker_path.is_file():
        raise StoreError(f"Refusing write/CLI mutation on unmarked workspace: {ws_real}", exit_code=1)
    marker = read(marker_path)
    if expected_run_id is not None and marker.get("run_id") != expected_run_id:
        raise StoreError(
            f"Clone marker run_id mismatch: expected {expected_run_id}, got {marker.get('run_id')}",
            exit_code=1,
        )
    protected = Path(base_data_dir) if base_data_dir is not None else Path(marker["base_data_dir"])
    if _norm_case(ws_real) == _norm_case(protected):
        raise StoreError("Refusing mutation: workspace resolves to protected base_data_dir", exit_code=1)
    if (ws_real / "bank.sqlite3").exists() and (protected / "bank.sqlite3").exists():
        if os.path.samefile(ws_real / "bank.sqlite3", protected / "bank.sqlite3"):
            raise StoreError("Refusing mutation: workspace bank.sqlite3 aliases base_data_dir", exit_code=1)
    return marker


def _open_ro(db_path: Path, *, immutable: bool = False) -> sqlite3.Connection:
    suffix = "?mode=ro&immutable=1" if immutable else "?mode=ro"
    conn = sqlite3.connect(db_path.resolve().as_uri() + suffix, uri=True)
    conn.execute("PRAGMA query_only=ON")
    conn.execute("PRAGMA temp_store=MEMORY")
    return conn


def inspect_db_counts(db_path: Path, *, immutable: bool = False) -> dict[str, Any]:
    """Read-only summary of core tables, profile/draft states, and ordered source_key hash."""
    with closing(_open_ro(db_path, immutable=immutable)) as db:
        tables = {r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()}
        counts: dict[str, int] = {}
        for t in ("questions", "retrieval_profiles", "solution_drafts", "recommendation_edges", "curriculum_nodes"):
            counts[t] = db.execute(f"SELECT COUNT(*) FROM {t}").fetchone()[0] if t in tables else 0

        keys = [r[0] for r in db.execute("SELECT source_key FROM questions ORDER BY source_key").fetchall()]
        keys_sha = hashlib.sha256(json.dumps(keys, ensure_ascii=False).encode("utf-8")).hexdigest()

        profile_states: Counter[str] = Counter()
        profile_inner_status: Counter[str] = Counter()
        if "retrieval_profiles" in tables:
            for (raw,) in db.execute("SELECT payload FROM retrieval_profiles").fetchall():
                obj = json.loads(raw)
                profile_states[str(obj.get("state") or "missing")] += 1
                inner = obj.get("profile") or {}
                profile_inner_status[str(inner.get("status") or "missing")] += 1

        draft_states: Counter[str] = Counter()
        if "solution_drafts" in tables:
            for (raw,) in db.execute("SELECT payload FROM solution_drafts").fetchall():
                obj = decode_solution_draft_blob(raw)
                draft_states[str(obj.get("state") or "missing")] += 1

    return {
        "table_counts": counts,
        "question_keys_sha256": keys_sha,
        "profile_states": dict(profile_states),
        "profile_inner_status": dict(profile_inner_status),
        "draft_states": dict(draft_states),
    }


def decode_solution_draft_blob(raw: Any) -> dict[str, Any]:
    """Decode solution_drafts.payload strictly (verifying gzip header + 16 MiB+1 bounded decompress)."""
    if isinstance(raw, memoryview):
        raw = raw.tobytes()
    if isinstance(raw, bytes):
        if len(raw) >= 3 and raw[:3] == b"\x1f\x8b\x08":
            with gzip.GzipFile(fileobj=_BytesView(raw)) as gz:
                decompressed = gz.read(MAX_DRAFT_DECOMPRESS_BYTES + 1)
            if len(decompressed) > MAX_DRAFT_DECOMPRESS_BYTES:
                raise StoreError("solution_drafts gzip payload exceeds 16 MiB safety bound", exit_code=1)
            return json.loads(decompressed.decode("utf-8"))
        # Legacy uncompressed UTF-8 JSON bytes check (only if strictly valid JSON object).
        if raw.startswith(b"{"):
            return json.loads(raw.decode("utf-8"))
        raise StoreError(f"Unsupported binary solution_drafts payload header: {raw[:4].hex()}", exit_code=1)
    if isinstance(raw, str):
        return json.loads(raw)
    raise StoreError(f"Unexpected solution_drafts payload type: {type(raw).__name__}", exit_code=1)


class _BytesView:
    """Minimal file-like object over immutable bytes for gzip.GzipFile without extra copies."""

    def __init__(self, data: bytes) -> None:
        self._data = data
        self._pos = 0

    def read(self, n: int = -1) -> bytes:
        if n < 0:
            chunk = self._data[self._pos :]
            self._pos = len(self._data)
            return chunk
        chunk = self._data[self._pos : self._pos + n]
        self._pos += len(chunk)
        return chunk

    def seek(self, offset: int, whence: int = 0) -> int:
        if whence == 0:
            self._pos = offset
        elif whence == 1:
            self._pos += offset
        elif whence == 2:
            self._pos = len(self._data) + offset
        return self._pos

    def tell(self) -> int:
        return self._pos


def _newest_mtime_ns(paths: tuple[Path, ...]) -> tuple[int, str]:
    newest = 0
    newest_path = ""
    for item in paths:
        if item.is_file():
            m = item.stat().st_mtime_ns
            if m > newest:
                newest, newest_path = m, str(item)
        elif item.is_dir():
            for root, _dirs, files in os.walk(item):
                for name in files:
                    p = Path(root) / name
                    m = p.stat().st_mtime_ns
                    if m > newest:
                        newest, newest_path = m, str(p)
    return newest, newest_path


def resolve_exe(
    explicit_exe: Path | None = None,
    *,
    include_print_inputs: bool = False,
    allow_stale_exe: bool = False,
) -> dict[str, Any]:
    """Select native feichang-math.exe checking freshness against Rust inputs before speed."""
    inputs = CORE_FRESHNESS_INPUTS + (PRINT_FRESHNESS_INPUTS if include_print_inputs else ())
    newest_src_ns, newest_src_path = _newest_mtime_ns(inputs)

    if explicit_exe is not None:
        p = Path(explicit_exe).resolve()
        if not p.is_file():
            raise StoreError(f"Explicit --exe not found: {p}", exit_code=3)
        st = p.stat()
        stale = st.st_mtime_ns < newest_src_ns
        if stale and not allow_stale_exe:
            raise StoreError(
                f"Explicit --exe ({p}) is older than Rust source {newest_src_path}; "
                f"rebuild first or pass --allow-stale-exe",
                exit_code=3,
            )
        return {
            "resolved_path": str(p),
            "size": st.st_size,
            "mtime_ns": st.st_mtime_ns,
            "sha256": digest(p),
            "newest_input_mtime_ns": newest_src_ns,
            "newest_input_path": newest_src_path,
            "stale_against_sources": stale,
            "selection_reason": "explicit",
        }

    candidates = [
        ("release", PROJECT / ".build/cargo-gnu/release/feichang-math.exe"),
        ("dev", PROJECT / "dev-runtime/feichang-math.exe"),
        ("debug", PROJECT / ".build/cargo-gnu/debug/feichang-math.exe"),
    ]
    existing = [(label, p.resolve(), p.stat()) for label, p in candidates if p.is_file()]
    if not existing:
        raise StoreError("No feichang-math.exe binary found under dev-runtime or .build/cargo-gnu", exit_code=3)

    fresh = [(label, p, st) for label, p, st in existing if st.st_mtime_ns >= newest_src_ns]
    if fresh:
        # Prefer newest binary; break near-ties (<= 60s) in favor of release > dev > debug.
        priority = {"release": 2, "dev": 1, "debug": 0}
        max_mtime = max(st.st_mtime_ns for _, _, st in fresh)
        near_top = [item for item in fresh if max_mtime - item[2].st_mtime_ns <= 60_000_000_000]
        label, p, st = max(near_top, key=lambda x: (priority[x[0]], x[2].st_mtime_ns))
        stale = False
        reason = f"auto_fresh_{label}"
    elif allow_stale_exe:
        label, p, st = max(existing, key=lambda x: x[2].st_mtime_ns)
        stale = True
        reason = f"auto_stale_override_{label}"
    else:
        detail = [f"{lbl}={p} (mtime_ns={st.st_mtime_ns})" for lbl, p, st in existing]
        raise StoreError(
            f"All local feichang-math.exe binaries are older than Rust source {newest_src_path} "
            f"(mtime_ns={newest_src_ns}); rebuild with migration/run-dev.ps1 -Build or pass --allow-stale-exe. "
            f"Found: {'; '.join(detail)}",
            exit_code=3,
        )

    return {
        "resolved_path": str(p),
        "size": st.st_size,
        "mtime_ns": st.st_mtime_ns,
        "sha256": digest(p),
        "newest_input_mtime_ns": newest_src_ns,
        "newest_input_path": newest_src_path,
        "stale_against_sources": stale,
        "selection_reason": reason,
    }


def ensure_clone_projection_current(
    *,
    ws: Path,
    exe: Path,
    tmp_dir: Path,
    expected_run_id: str | None = None,
) -> bool:
    """Upgrade rebuildable SQLite projection/edges schema on a marked writable clone W if EXE requires a newer version.

    Never mutates base_data_dir or frozen B0. Uses a 0-entry `edges-import` (`Workspace::open`) followed by
    `checkpoint(ws)` so subsequent `ReadOnlySnapshot` commands (`validate`, `edges-validate`, `candidates`,
    `preclassify`, `audit-graph`, `inspect-snapshot`) succeed on clones taken from older-projection DBs.
    """
    ws = Path(ws).resolve()
    exe = Path(exe).resolve()
    assert_marked_writable_ws(ws, expected_run_id=expected_run_id)
    with tempfile.TemporaryDirectory(dir=tmp_dir) as stage:
        empty_edges = Path(stage) / "empty_edges.json"
        write(empty_edges, payload([], edges=True))
        try:
            native("edges-validate", ws, "--sidecar", empty_edges, exe=exe, tmp_dir=tmp_dir)
            return False
        except ValueError as exc:
            msg = str(exc)
            if not any(tok in msg for tok in ("投影版本过旧", "投影版本", "升级", "schema")):
                raise
        # Open via Workspace::open with a 0-entry edges-import (0 data mutations; rebuilds projections cleanly).
        native("edges-import", ws, "--sidecar", empty_edges, exe=exe, tmp_dir=tmp_dir)
        checkpoint(ws)
        edge_rep = native("edges-validate", ws, "--sidecar", empty_edges, exe=exe, tmp_dir=tmp_dir)
        if edge_rep.get("valid") is not True or edge_rep.get("source_checked") is not True:
            raise StoreError(f"Clone projection upgrade failed post-check: {edge_rep}", exit_code=3)
        return True


def probe_exe_capabilities(
    *,
    exe: Path,
    probe_ws: Path,
    mode: str,
    tmp_dir: Path,
    sample_id: int | None = None,
) -> dict[str, Any]:
    """Run read-only micro-contract probes (never relies on nonexistent `retrieval --help`)."""
    exe = Path(exe).resolve()
    probe_ws = Path(probe_ws).resolve()
    checks: dict[str, Any] = {"mode": mode, "exe_sha256": digest(exe)}

    if mode == "package":
        res = subprocess.run([str(exe), "course", "--help"], capture_output=True, text=True, encoding="utf-8")
        if res.returncode != 0 or "course import" not in res.stdout:
            raise StoreError(f"EXE failed course --help capability probe: {res.stderr or res.stdout}", exit_code=3)
        checks["course_help_ok"] = True

    with tempfile.TemporaryDirectory(dir=tmp_dir) as stage:
        empty_edges = Path(stage) / "empty_edges.json"
        write(empty_edges, payload([], edges=True))
        edge_rep = native("edges-validate", probe_ws, "--sidecar", empty_edges, exe=exe, tmp_dir=tmp_dir)
        if edge_rep.get("valid") is not True or edge_rep.get("source_checked") is not True:
            raise StoreError(f"EXE edges-validate capability probe unexpected output: {edge_rep}", exit_code=3)
        checks["edges_validate_ok"] = True

        if sample_id is None:
            with closing(_open_ro(probe_ws / "bank.sqlite3")) as db:
                row = db.execute("SELECT id FROM questions ORDER BY id LIMIT 1").fetchone()
                sample_id = int(row[0]) if row else None

        if sample_id is not None:
            insp = native("inspect-snapshot", probe_ws, "--ids", str(sample_id), exe=exe, tmp_dir=tmp_dir)
            if not isinstance(insp, list) or len(insp) != 1 or "retrieval" not in insp[0]:
                raise StoreError(f"EXE inspect-snapshot probe returned invalid structure", exit_code=3)
            checks["inspect_snapshot_ok"] = True

            cand_out = Path(stage) / "cand_probe.json"
            cand = native_file(
                "candidates",
                probe_ws,
                cand_out,
                "--ids",
                str(sample_id),
                "--top-k",
                "1",
                exe=exe,
                tmp_dir=tmp_dir,
            )
            if cand.get("format") != "math-bank-candidates" or "documents" not in cand or "sources" not in cand:
                raise StoreError("EXE candidates probe returned unexpected structure", exit_code=3)
            checks["candidates_ok"] = True

    checks["seed_sha256"] = {
        "curriculum": digest(CURRICULUM_SEED_PATH) if CURRICULUM_SEED_PATH.is_file() else "",
        "models": digest(MODELS_SEED_PATH) if MODELS_SEED_PATH.is_file() else "",
        "anchors": digest(ANCHORS_SEED_PATH) if ANCHORS_SEED_PATH.is_file() else "",
    }
    return checks


def utf16_cmdline_units(argv: list[str]) -> int:
    """Measure exact Windows CreateProcess UTF-16 code units including NUL terminator."""
    cmdline = subprocess.list2cmdline(argv)
    return len(cmdline.encode("utf-16-le")) // 2 + 1


def chunk_ids_for_argv(
    ids: list[int],
    *,
    prefix_argv: list[str],
    suffix_argv: list[str] | None = None,
    budget_units: int = UTF16_CMD_BUDGET,
    max_per_chunk: int = EXPORT_MAX_IDS_PER_CHUNK,
) -> list[list[int]]:
    """Greedily chunk unique positive i64 IDs preserving order within UTF-16 CLI budget."""
    if not ids:
        return []
    if max_per_chunk < 1:
        raise ValueError("max_per_chunk must be >= 1")
    seen: set[int] = set()
    clean: list[int] = []
    for raw in ids:
        if isinstance(raw, bool) or not isinstance(raw, int) or raw <= 0:
            raise ValueError(f"Invalid question ID: {raw!r}")
        if raw in seen:
            raise ValueError(f"Duplicate question ID in chunk request: {raw}")
        seen.add(raw)
        clean.append(raw)

    suffix = list(suffix_argv or [])
    chunks: list[list[int]] = []
    cur: list[int] = []
    for qid in clean:
        trial = cur + [qid]
        argv = [*prefix_argv, "--ids", ",".join(map(str, trial)), *suffix]
        units = utf16_cmdline_units(argv)
        if units > budget_units or len(trial) > max_per_chunk:
            if not cur:
                raise StoreError(
                    f"Single ID {qid} exceeds UTF-16 command-line budget ({units} > {budget_units}); shorten output paths",
                    exit_code=1,
                )
            chunks.append(cur)
            cur = [qid]
            single_argv = [*prefix_argv, "--ids", str(qid), *suffix]
            if utf16_cmdline_units(single_argv) > budget_units:
                raise StoreError(
                    f"Single ID {qid} exceeds UTF-16 command-line budget; shorten output paths",
                    exit_code=1,
                )
        else:
            cur = trial
    if cur:
        chunks.append(cur)
    return chunks


def export_questions_chunked(
    *,
    ws: Path,
    ids: list[int],
    dest: Path,
    exe: Path,
    tmp_dir: Path,
    budget_units: int = UTF16_CMD_BUDGET,
    max_per_chunk: int = EXPORT_MAX_IDS_PER_CHUNK,
) -> dict[str, Any]:
    """Run `retrieval export` in safe UTF-16 chunks and merge entries strictly in requested order."""
    if not ids:
        doc = {"format": "math-bank-retrieval-input", "version": 1, "entries": []}
        write(dest, doc)
        return doc
    ws = Path(ws).resolve()
    exe = Path(exe).resolve()
    dest = Path(dest).resolve()
    merged_by_id: dict[int, dict[str, Any]] = {}
    fmt = "math-bank-retrieval-input"
    ver = 1

    with tempfile.TemporaryDirectory(dir=tmp_dir) as stage:
        stage_dir = Path(stage)
        # Measure budget with realistic chunk filename length.
        sample_out = str(stage_dir / "export_chunk_9999.json")
        chunks = chunk_ids_for_argv(
            ids,
            prefix_argv=[str(exe), "retrieval", "export", "--data-dir", str(ws)],
            suffix_argv=["--output", sample_out],
            budget_units=budget_units,
            max_per_chunk=max_per_chunk,
        )
        for idx, chunk in enumerate(chunks, 1):
            out_file = stage_dir / f"export_chunk_{idx:04d}.json"
            res = subprocess.run(
                [
                    str(exe),
                    "retrieval",
                    "export",
                    "--data-dir",
                    str(ws),
                    "--ids",
                    ",".join(map(str, chunk)),
                    "--output",
                    str(out_file),
                ],
                capture_output=True,
                text=True,
                encoding="utf-8",
            )
            if res.returncode != 0:
                raise StoreError(f"retrieval export chunk {idx} failed: {res.stderr or res.stdout}", exit_code=1)
            part = read(out_file)
            if part.get("format") != fmt or part.get("version") != ver:
                raise StoreError(f"Unexpected export chunk format/version: {part.get('format')}/{part.get('version')}", exit_code=1)
            entries = part.get("entries") or []
            if len(entries) != len(chunk):
                raise StoreError(f"Export chunk {idx} returned {len(entries)} entries for {len(chunk)} ids", exit_code=1)
            for ent in entries:
                eid = int(ent["id"])
                if eid in merged_by_id:
                    raise StoreError(f"Duplicate id {eid} across export chunks", exit_code=1)
                merged_by_id[eid] = ent

    if set(merged_by_id.keys()) != set(ids):
        missing = sorted(set(ids) - set(merged_by_id.keys()))
        raise StoreError(f"Export missing requested ids: {missing[:10]}", exit_code=1)
    ordered_entries = [merged_by_id[qid] for qid in ids]
    if len({e["source_key"] for e in ordered_entries}) != len(ordered_entries):
        raise StoreError("Duplicate source_key across exported entries", exit_code=1)

    doc = {"format": fmt, "version": ver, "entries": ordered_entries}
    write(dest, doc)
    # `retrieval export` uses Workspace::open (WAL mode); checkpoint marked writable clones so
    # subsequent ReadOnlySnapshot calls (`validate`, `candidates`, `inspect-snapshot`) succeed cleanly.
    if (ws / CLONE_MARKER_NAME).is_file():
        checkpoint(ws)
    return doc


def inspect_snapshot_chunked(
    *,
    ws: Path,
    ids: list[int],
    dest: Path,
    exe: Path,
    tmp_dir: Path,
    budget_units: int = UTF16_CMD_BUDGET,
    max_per_chunk: int = INSPECT_MAX_IDS_PER_CHUNK,
) -> list[dict[str, Any]]:
    """Run `retrieval inspect-snapshot` in safe UTF-16 chunks, returning records in requested order."""
    if not ids:
        write(dest, [])
        return []
    ws = Path(ws).resolve()
    exe = Path(exe).resolve()
    chunks = chunk_ids_for_argv(
        ids,
        prefix_argv=[str(exe), "retrieval", "inspect-snapshot", "--data-dir", str(ws)],
        budget_units=budget_units,
        max_per_chunk=max_per_chunk,
    )
    by_id: dict[int, dict[str, Any]] = {}
    for idx, chunk in enumerate(chunks, 1):
        rows = native("inspect-snapshot", ws, "--ids", ",".join(map(str, chunk)), exe=exe, tmp_dir=tmp_dir)
        if not isinstance(rows, list) or len(rows) != len(chunk):
            raise StoreError(f"inspect-snapshot chunk {idx} returned malformed list", exit_code=1)
        for item in rows:
            qid = int(item["retrieval"]["id"])
            if qid in by_id:
                raise StoreError(f"Duplicate id {qid} in inspect-snapshot", exit_code=1)
            by_id[qid] = item
    if set(by_id.keys()) != set(ids):
        raise StoreError("inspect-snapshot missing requested IDs", exit_code=1)
    ordered = [by_id[qid] for qid in ids]
    write(dest, ordered)
    return ordered


def run_course_preview(
    *,
    zip_path: Path,
    ws: Path,
    report_path: Path,
    exe: Path,
    expected_run_id: str | None = None,
) -> dict[str, Any]:
    """Run `course import <zip> --data-dir <W> --preview-only --report <private_report>`."""
    assert_marked_writable_ws(ws, expected_run_id=expected_run_id)
    zip_abs = Path(zip_path).resolve()
    if not zip_abs.is_file():
        raise StoreError(f"Course ZIP not found: {zip_abs}", exit_code=2)
    report_abs = Path(report_path).resolve()
    report_abs.parent.mkdir(parents=True, exist_ok=True)
    res = subprocess.run(
        [
            str(exe),
            "course",
            "import",
            str(zip_abs),
            "--data-dir",
            str(ws.resolve()),
            "--preview-only",
            "--report",
            str(report_abs),
        ],
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    if res.returncode != 0 or not report_abs.is_file():
        raise StoreError(f"course import --preview-only failed: {res.stderr or res.stdout}", exit_code=1)
    checkpoint(ws)
    return read(report_abs)


def run_course_import(
    *,
    zip_path: Path,
    ws: Path,
    report_path: Path,
    exe: Path,
    use_incoming: list[str] | None = None,
    expected_run_id: str | None = None,
) -> dict[str, Any]:
    """Apply `course import` on marked clone W. Never uses --use-incoming unless explicitly provided."""
    assert_marked_writable_ws(ws, expected_run_id=expected_run_id)
    zip_abs = Path(zip_path).resolve()
    report_abs = Path(report_path).resolve()
    report_abs.parent.mkdir(parents=True, exist_ok=True)
    argv = [
        str(exe),
        "course",
        "import",
        str(zip_abs),
        "--data-dir",
        str(ws.resolve()),
        "--report",
        str(report_abs),
    ]
    if use_incoming:
        argv.append("--use-incoming")
        argv.extend(use_incoming)
    if utf16_cmdline_units(argv) > UTF16_CMD_BUDGET:
        raise StoreError(
            "course import --use-incoming list exceeds Windows UTF-16 command-line budget; split or resolve separately",
            exit_code=21,
        )
    res = subprocess.run(argv, capture_output=True, text=True, encoding="utf-8")
    if res.returncode != 0 or not report_abs.is_file():
        raise StoreError(f"course import apply failed: {res.stderr or res.stdout}", exit_code=1)
    checkpoint(ws)
    return read(report_abs)


def read_curriculum_nodes_from_ws(ws: Path) -> dict[str, Any]:
    """Load curriculum_nodes dynamically from cloned DB and intersect with compiled 6-vol seed."""
    seed_rows = read(CURRICULUM_SEED_PATH)
    seed_by_id = {n["id"]: n for n in seed_rows}

    db_nodes: dict[str, dict[str, Any]] = {}
    with closing(_open_ro(Path(ws) / "bank.sqlite3")) as db:
        for row_id, raw in db.execute("SELECT id, payload FROM curriculum_nodes ORDER BY id").fetchall():
            obj = json.loads(raw)
            if obj.get("id") != row_id:
                raise StoreError(f"curriculum_nodes id mismatch: key={row_id} payload.id={obj.get('id')}", exit_code=1)
            db_nodes[row_id] = obj

    # Valid IDs accepted by Rust retrieval::validate are strictly those in compiled seed.
    valid_ids = sorted(set(db_nodes.keys()) & set(seed_by_id.keys()))
    nodes = [db_nodes[nid] for nid in valid_ids]
    by_id = {n["id"]: n for n in nodes}

    # Build human-readable hierarchy path for classification prompts.
    hierarchy: list[dict[str, Any]] = []
    for n in nodes:
        chain: list[str] = []
        cur = n
        seen_chain: set[str] = set()
        while cur is not None and cur["id"] not in seen_chain:
            seen_chain.add(cur["id"])
            chain.append(str(cur.get("title") or cur["id"]))
            pid = cur.get("parent_id")
            cur = by_id.get(pid) if pid else None
        hierarchy.append(
            {
                "id": n["id"],
                "kind": n.get("kind"),
                "volume": n.get("volume"),
                "code": n.get("code"),
                "title": n.get("title"),
                "parent_id": n.get("parent_id"),
                "path_zh": " / ".join(reversed(chain)),
            }
        )

    raw_bytes = json.dumps(nodes, ensure_ascii=False, sort_keys=True).encode("utf-8")
    kind_by_id = {n["id"]: str(n.get("kind") or "") for n in nodes}
    teachable_ids = [nid for nid in valid_ids if kind_by_id.get(nid) not in ("edition", "volume")]
    return {
        "count": len(nodes),
        "db_only_ids": sorted(set(db_nodes.keys()) - set(seed_by_id.keys())),
        "seed_only_ids": sorted(set(seed_by_id.keys()) - set(db_nodes.keys())),
        "nodes_sha256": hashlib.sha256(raw_bytes).hexdigest(),
        "valid_ids": valid_ids,
        "teachable_ids": teachable_ids,
        "kind_by_id": kind_by_id,
        "nodes": nodes,
        "hierarchy": hierarchy,
    }


def read_all_questions_and_enrichment(ws: Path) -> dict[str, Any]:
    """Read complete question metadata, outer/inner retrieval_profiles, and gzip solution_drafts."""
    ws = Path(ws).resolve()
    questions_by_key: dict[str, dict[str, Any]] = {}
    questions_by_id: dict[int, dict[str, Any]] = {}
    profiles_by_key: dict[str, dict[str, Any]] = {}
    drafts_by_key: dict[str, dict[str, Any]] = {}

    with closing(_open_ro(ws / "bank.sqlite3")) as db:
        for qid, sk, raw in db.execute("SELECT id, source_key, payload FROM questions ORDER BY id").fetchall():
            q = json.loads(raw)
            q_rec = {
                "id": int(qid),
                "source_key": sk,
                "course_id": q.get("course_id") or "",
                "question_type": q.get("question_type") or "",
                "chapter": q.get("chapter") or "",
                "lesson": q.get("lesson") or "",
                "revision": int(q.get("revision") or 1),
                "answer_html": q.get("answer_html") or "",
                "answer_reviewed": bool(q.get("answer_reviewed", False)),
                "pages": q.get("pages") or [],
                "stem_html": q.get("stem_html") or "",
                "raw_payload": q,
            }
            questions_by_key[sk] = q_rec
            questions_by_id[int(qid)] = q_rec

        tables = {r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()}
        if "retrieval_profiles" in tables:
            for sk, raw in db.execute("SELECT id, payload FROM retrieval_profiles").fetchall():
                stored = json.loads(raw)
                profiles_by_key[sk] = {
                    "state": stored.get("state"),
                    "source_basis": stored.get("source_basis"),
                    "canonical_digest": stored.get("canonical_digest"),
                    "profile": stored.get("profile") or {},
                }
        if "solution_drafts" in tables:
            for sk, raw in db.execute("SELECT id, payload FROM solution_drafts").fetchall():
                drafts_by_key[sk] = decode_solution_draft_blob(raw)

    return {
        "questions_by_key": questions_by_key,
        "questions_by_id": questions_by_id,
        "profiles_by_key": profiles_by_key,
        "drafts_by_key": drafts_by_key,
    }


def select_existing_keys(
    ws: Path,
    *,
    course_id: str | None = None,
    source_keys_file: Path | None = None,
) -> list[str]:
    """Deterministically select existing target source_keys for edges-only mode."""
    if bool(course_id) == bool(source_keys_file):
        raise StoreError("edges-only requires exactly one of --course-id or --existing-source-keys", exit_code=2)

    ws = Path(ws).resolve()
    with closing(_open_ro(ws / "bank.sqlite3")) as db:
        if course_id is not None:
            rows = db.execute(
                "SELECT source_key FROM questions WHERE json_extract(payload, '$.course_id') = ? ORDER BY source_key",
                (course_id,),
            ).fetchall()
            keys = [r[0] for r in rows]
            if not keys:
                raise StoreError(f"No questions found in workspace for course_id={course_id!r}", exit_code=2)
            return keys

        raw_keys = read(source_keys_file)
        if not isinstance(raw_keys, list) or not raw_keys or not all(isinstance(k, str) and k.strip() for k in raw_keys):
            raise StoreError(f"--existing-source-keys must be a non-empty JSON array of strings: {source_keys_file}", exit_code=2)
        if len(set(raw_keys)) != len(raw_keys):
            raise StoreError("Duplicate source_key in --existing-source-keys", exit_code=2)
        all_keys = {r[0] for r in db.execute("SELECT source_key FROM questions").fetchall()}
        missing = [k for k in raw_keys if k not in all_keys]
        if missing:
            raise StoreError(f"Requested existing source_keys not found in workspace: {missing[:10]}", exit_code=2)
        return list(raw_keys)


def export_edges_map(
    *,
    ws: Path,
    dest: Path,
    exe: Path,
    tmp_dir: Path,
) -> tuple[list[dict[str, Any]], dict[tuple[str, str, str, str], dict[str, Any]]]:
    """Run `retrieval edges-export` and index by logical 4-tuple K."""
    doc = native_file("edges-export", ws, dest, exe=exe, tmp_dir=tmp_dir)
    entries = list(doc.get("entries") or [])
    by_k: dict[tuple[str, str, str, str], dict[str, Any]] = {}
    for e in entries:
        k = (e["source_key"], e["source_scope"], e["target_key"], e["target_scope"])
        if k in by_k:
            raise StoreError(f"Duplicate edge logical key in workspace export: {k}", exit_code=1)
        by_k[k] = e
    return entries, by_k


def run_candidates_full(
    *,
    ws: Path,
    dest: Path,
    exe: Path,
    tmp_dir: Path,
    top_k: int = 12,
) -> dict[str, Any]:
    """Run single full-bank `retrieval candidates --top-k K` (no --ids)."""
    doc = native_file("candidates", ws, dest, "--top-k", str(top_k), exe=exe, tmp_dir=tmp_dir)
    if doc.get("format") != "math-bank-candidates":
        raise StoreError(f"Unexpected candidates output format: {doc.get('format')}", exit_code=1)
    return doc


def run_candidates_v3(
    *,
    ws: Path,
    dest: Path,
    exe: Path,
    tmp_dir: Path,
    top_k: int = 12,
    ids: list[int] | None = None,
    cluster_aware: bool = True,
    exclude_judged: bool = True,
    per_part: bool = True,
) -> dict[str, Any]:
    """Run upgraded V3 `retrieval candidates --cluster-aware --exclude-judged --per-part` (V3_CONTRACT Section 5.2)."""
    extra: list[str] = ["--top-k", str(top_k)]
    if ids:
        extra.extend(["--ids", ",".join(map(str, ids))])
    if cluster_aware:
        extra.append("--cluster-aware")
    if exclude_judged:
        extra.append("--exclude-judged")
    if per_part:
        extra.append("--per-part")
    doc = native_file("candidates", ws, dest, *extra, exe=exe, tmp_dir=tmp_dir)
    if doc.get("format") != "math-bank-candidates":
        raise StoreError(f"Unexpected V3 candidates output format: {doc.get('format')}", exit_code=1)
    return doc


def run_preclassify(
    *,
    ws: Path,
    dest: Path,
    exe: Path,
    tmp_dir: Path,
    ids: list[int] | None = None,
    budget_units: int = UTF16_CMD_BUDGET,
) -> dict[str, Any]:
    """Run Rust `retrieval preclassify` (V3_CONTRACT Section 5.1) with UTF-16 chunking when ids are large."""
    ws = Path(ws).resolve()
    exe = Path(exe).resolve()
    dest = Path(dest).resolve()
    if ids is not None and not ids:
        empty = {"format": "math-bank-preclassify", "version": 1, "catalogue_version": 2, "items": []}
        write(dest, empty)
        return empty
    if not ids:
        doc = native_file("preclassify", ws, dest, exe=exe, tmp_dir=tmp_dir)
        if doc.get("format") != "math-bank-preclassify":
            raise StoreError(f"Unexpected preclassify output format: {doc.get('format')}", exit_code=1)
        return doc

    merged_items: list[dict[str, Any]] = []
    meta_doc: dict[str, Any] = {}
    with tempfile.TemporaryDirectory(dir=tmp_dir) as stage:
        stage_dir = Path(stage)
        sample_out = str(stage_dir / "pre_chunk_9999.json")
        chunks = chunk_ids_for_argv(
            ids,
            prefix_argv=[str(exe), "retrieval", "preclassify", "--data-dir", str(ws)],
            suffix_argv=["--output", sample_out],
            budget_units=budget_units,
            max_per_chunk=EXPORT_MAX_IDS_PER_CHUNK,
        )
        for idx, chunk in enumerate(chunks, 1):
            out_file = stage_dir / f"pre_chunk_{idx:04d}.json"
            part = native_file(
                "preclassify",
                ws,
                out_file,
                "--ids",
                ",".join(map(str, chunk)),
                exe=exe,
                tmp_dir=tmp_dir,
            )
            if part.get("format") != "math-bank-preclassify":
                raise StoreError(f"Unexpected preclassify chunk format: {part.get('format')}", exit_code=1)
            if not meta_doc:
                meta_doc = {k: v for k, v in part.items() if k != "items"}
            merged_items.extend(part.get("items") or [])
    final_doc = {**meta_doc, "items": merged_items}
    write(dest, final_doc)
    return final_doc


def run_audit_graph(
    *,
    ws: Path,
    dest: Path,
    exe: Path,
    tmp_dir: Path,
) -> dict[str, Any]:
    """Run Rust `retrieval audit-graph` (V3_CONTRACT Section 5.3)."""
    doc = native_file("audit-graph", ws, dest, exe=exe, tmp_dir=tmp_dir)
    if doc.get("format") != "math-bank-graph-audit":
        raise StoreError(f"Unexpected audit-graph output format: {doc.get('format')}", exit_code=1)
    return doc


def detect_v3_cli_capabilities(exe: Path) -> dict[str, bool]:
    """Probe whether `feichang-math.exe` recognizes V3 retrieval subcommands & flags without relying on `--help`.

    Rust `retrieval_cli.rs` validates subcommand & CLI flags before checking `--data-dir`:
    recognized V3 invocations fail with `缺少--data-dir`, whereas unsupported ones fail with
    `未知retrieval子命令` or `不支持或重复的CLI参数`.
    """
    caps = {"preclassify": False, "audit_graph": False, "cluster_aware_candidates": False}
    exe_str = str(Path(exe).resolve())

    def _recognized(args: list[str]) -> bool:
        try:
            res = subprocess.run([exe_str, "retrieval", *args], capture_output=True, text=True, encoding="utf-8")
            msg = (res.stdout or "") + "\n" + (res.stderr or "")
            return ("缺少--data-dir" in msg) and ("未知retrieval子命令" not in msg) and ("不支持或重复的CLI参数" not in msg)
        except Exception:
            return False

    caps["preclassify"] = _recognized(["preclassify"])
    caps["audit_graph"] = _recognized(["audit-graph"])
    caps["cluster_aware_candidates"] = _recognized(["candidates", "--cluster-aware", "--exclude-judged", "--per-part"])
    return caps


def strict_validate_sidecar(
    *,
    ws: Path,
    sidecar_path: Path,
    exe: Path,
    tmp_dir: Path,
    expected_count: int,
    allow_style_warnings: bool = False,
) -> dict[str, Any]:
    """Run native `retrieval validate --data-dir` enforcing zero style warnings by default."""
    report = native("validate", ws, "--sidecar", sidecar_path, exe=exe, tmp_dir=tmp_dir)
    if report.get("valid") is not True or report.get("source_checked") is not True:
        raise StoreError(f"Native sidecar validation failed source_checked/valid: {report}", exit_code=2)
    if int(report.get("entries", -1)) != expected_count:
        raise StoreError(
            f"Native sidecar validation entry count mismatch: got {report.get('entries')}, expected {expected_count}",
            exit_code=2,
        )
    warnings = report.get("style_warnings") or []
    counts = report.get("style_warning_counts") or {}
    if (warnings or counts) and not allow_style_warnings:
        raise StoreError(
            f"Native sidecar validation reported non-zero style warnings: {counts}",
            exit_code=2,
            details={"style_warnings": warnings, "style_warning_counts": counts},
        )
    return report


def import_profiles_twice(
    *,
    ws: Path,
    sidecar_path: Path,
    exe: Path,
    tmp_dir: Path,
    expected_run_id: str | None = None,
) -> list[dict[str, Any]]:
    """Double idempotent `retrieval import` on marked W followed by WAL checkpoint."""
    assert_marked_writable_ws(ws, expected_run_id=expected_run_id)
    entries = read(sidecar_path).get("entries") or []
    if not entries:
        raise StoreError("Cannot import empty retrieval profile sidecar", exit_code=2)
    first = native("import", ws, "--sidecar", sidecar_path, exe=exe, tmp_dir=tmp_dir)
    second = native("import", ws, "--sidecar", sidecar_path, exe=exe, tmp_dir=tmp_dir)
    if second.get("applied") != 0 or second.get("unchanged") != len(entries):
        raise StoreError(
            f"Second retrieval import was not idempotent: first={first} second={second}",
            exit_code=1,
        )
    checkpoint(ws)
    return [first, second]


def _canon_edge_row(row: dict[str, Any]) -> dict[str, Any]:
    """Normalize optional Rust Edge serde defaults (`directed=false`, empty/None `origin`/`inferred_from`) for round-trip equality."""
    out = dict(row)
    if bool(out.get("directed", False)):
        out["directed"] = True
    else:
        out.pop("directed", None)
    if not out.get("origin"):
        out.pop("origin", None)
    if not out.get("inferred_from"):
        out.pop("inferred_from", None)
    return out


def import_edges_twice_and_verify(
    *,
    ws: Path,
    sidecar_path: Path,
    exe: Path,
    tmp_dir: Path,
    pre_edges_by_k: dict[tuple[str, str, str, str], dict[str, Any]],
    allow_overwrite_existing: bool = False,
    expected_run_id: str | None = None,
) -> dict[str, Any]:
    """Validate, double idempotent `edges-import`, and verify exact semantic round-trip E1 == E2 == E0 (+) delta."""
    assert_marked_writable_ws(ws, expected_run_id=expected_run_id)
    doc = read(sidecar_path)
    delta_entries = list(doc.get("entries") or [])
    delta_by_k: dict[tuple[str, str, str, str], dict[str, Any]] = {}
    for e in delta_entries:
        k = (e["source_key"], e["source_scope"], e["target_key"], e["target_scope"])
        if k in delta_by_k:
            raise StoreError(f"Duplicate K in incremental edge sidecar: {k}", exit_code=2)
        delta_by_k[k] = e

    overlapping = sorted(set(delta_by_k.keys()) & set(pre_edges_by_k.keys()))
    if overlapping and not allow_overwrite_existing:
        raise StoreError(
            f"Incremental edges-import attempted to overwrite {len(overlapping)} existing K without approval",
            exit_code=21,
            details={"overlapping_keys": [list(k) for k in overlapping[:20]]},
        )

    val = native("edges-validate", ws, "--sidecar", sidecar_path, exe=exe, tmp_dir=tmp_dir)
    if val.get("valid") is not True or val.get("source_checked") is not True:
        raise StoreError(f"edges-validate failed: {val}", exit_code=2)

    pre_canon = {k: _canon_edge_row(v) for k, v in pre_edges_by_k.items()}
    delta_canon = {k: _canon_edge_row(v) for k, v in delta_by_k.items()}
    expected_after = dict(pre_canon)
    expected_after.update(delta_canon)

    expected_first_applied = sum(
        1 for k, e in delta_canon.items() if k not in pre_canon or pre_canon[k] != e
    )

    first = native("edges-import", ws, "--sidecar", sidecar_path, exe=exe, tmp_dir=tmp_dir)
    checkpoint(ws)
    with tempfile.TemporaryDirectory(dir=tmp_dir) as stage:
        stage_dir = Path(stage)
        _, e1 = export_edges_map(ws=ws, dest=stage_dir / "e1.json", exe=exe, tmp_dir=tmp_dir)
        second = native("edges-import", ws, "--sidecar", sidecar_path, exe=exe, tmp_dir=tmp_dir)
        checkpoint(ws)
        _, e2 = export_edges_map(ws=ws, dest=stage_dir / "e2.json", exe=exe, tmp_dir=tmp_dir)

    if first.get("applied") != expected_first_applied:
        raise StoreError(
            f"First edges-import applied={first.get('applied')} != expected {expected_first_applied}",
            exit_code=1,
        )
    if second.get("applied") != 0 or second.get("unchanged") != len(delta_entries):
        raise StoreError(
            f"Second edges-import was not idempotent: first={first} second={second}",
            exit_code=1,
        )
    e1_canon = {k: _canon_edge_row(v) for k, v in e1.items()}
    e2_canon = {k: _canon_edge_row(v) for k, v in e2.items()}
    if e1_canon != expected_after or e2_canon != expected_after:
        diff_keys = [
            k for k in sorted(set(e1_canon) | set(expected_after))
            if e1_canon.get(k) != expected_after.get(k)
        ][:5]
        raise StoreError(
            f"Semantic round-trip mismatch after edges-import: E0={len(pre_edges_by_k)} "
            f"delta={len(delta_by_k)} E1={len(e1)} E2={len(e2)} expected={len(expected_after)} "
            f"sample_diff_keys={diff_keys}",
            exit_code=1,
        )

    return {
        "validate": val,
        "first_import": first,
        "second_import": second,
        "pre_count": len(pre_edges_by_k),
        "delta_count": len(delta_entries),
        "post_count": len(e2),
        "net_added": len(e2) - len(pre_edges_by_k),
        "overwritten_count": len(overlapping),
        "roundtrip_verified": True,
    }


def reconcile_course_import(
    *,
    b0: Path,
    w: Path,
    preview_report: dict[str, Any],
    apply_report: dict[str, Any],
    exe: Path,
    tmp_dir: Path,
    private_dir: Path,
    before_export_doc: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Reconcile before/after course import state using 3-way actual digests (not just preview fields)."""
    before_state = read_all_questions_and_enrichment(b0)
    after_state = read_all_questions_and_enrichment(w)

    preview_changes = list(preview_report.get("changes") or [])
    preview_keys = [c["key"] for c in preview_changes]
    if len(preview_keys) != len(set(preview_keys)):
        raise StoreError("Duplicate keys in course import preview changes", exit_code=1)

    qids = [int(x) for x in (apply_report.get("question_ids") or [])]
    if len(qids) != len(preview_keys):
        raise StoreError(
            f"course import question_ids count ({len(qids)}) != preview changes count ({len(preview_keys)})",
            exit_code=1,
        )

    # Verify exact key ordering and uniqueness against W questions table.
    after_keys = []
    for qid in qids:
        rec = after_state["questions_by_id"].get(qid)
        if rec is None:
            raise StoreError(f"course import returned missing question id={qid}", exit_code=1)
        after_keys.append(rec["source_key"])
    if after_keys != preview_keys:
        raise StoreError("course import question_ids key order diverges from preview changes", exit_code=1)

    # Export after-merge questions via native retrieval export to get canonical content_digest/asset_hashes/answer_digest.
    after_export = export_questions_chunked(
        ws=w,
        ids=qids,
        dest=private_dir / "after_course_export.json",
        exe=exe,
        tmp_dir=tmp_dir,
    )
    after_exp_by_key = {e["source_key"]: e for e in after_export["entries"]}

    # Use pre-captured before_export_doc (taken from W BEFORE course import so frozen B0 is never opened RW).
    before_exp_by_key: dict[str, dict[str, Any]] = {}
    if before_export_doc is not None:
        before_exp_by_key = {e["source_key"]: e for e in before_export_doc.get("entries") or []}

    change_by_key = {c["key"]: c for c in preview_changes}
    reconciled_items: list[dict[str, Any]] = []
    decision_blockers: list[dict[str, Any]] = []

    for qid, sk in zip(qids, preview_keys):
        chg = change_by_key[sk]
        kind = str(chg.get("kind") or "")
        fields = list(chg.get("fields") or [])
        after_exp = after_exp_by_key[sk]
        before_exp = before_exp_by_key.get(sk)
        stored_prof = before_state["profiles_by_key"].get(sk)
        stored_draft = before_state["drafts_by_key"].get(sk)
        after_q = after_state["questions_by_key"][sk]
        before_q = before_state["questions_by_key"].get(sk)

        is_new = before_q is None
        content_changed = is_new or (
            before_exp is not None
            and (
                before_exp["content_digest"] != after_exp["content_digest"]
                or before_exp["asset_hashes"] != after_exp["asset_hashes"]
            )
        )
        answer_digest_changed = (not is_new) and (
            (before_exp is not None and before_exp["answer_digest"] != after_exp["answer_digest"])
            or (
                stored_prof is not None
                and stored_prof["profile"].get("answer_digest") != after_exp["answer_digest"]
            )
        )
        missing_profile = stored_prof is None
        profile_stale_after = (
            after_state["profiles_by_key"].get(sk, {}).get("state") == "stale"
        )
        draft_protected = stored_draft is not None and stored_draft.get("state") in ("adopted", "rejected")

        needs_solve = is_new or content_changed or missing_profile or profile_stale_after
        needs_reference_refresh = (not needs_solve) and answer_digest_changed
        needs_enrichment = needs_solve or needs_reference_refresh

        if draft_protected and needs_enrichment:
            decision_blockers.append(
                {
                    "code": "teacher_protected_draft",
                    "source_key": sk,
                    "qid": qid,
                    "draft_state": stored_draft.get("state"),
                    "reason": "Teacher already adopted/rejected draft; refusing silent overwrite",
                }
            )

        reconciled_items.append(
            {
                "qid": qid,
                "source_key": sk,
                "preview_kind": kind,
                "preview_fields": fields,
                "is_new": is_new,
                "content_changed": content_changed,
                "answer_digest_changed": answer_digest_changed,
                "missing_profile": missing_profile,
                "profile_stale_after": profile_stale_after,
                "draft_protected": draft_protected,
                "needs_solve": needs_solve,
                "needs_reference_refresh": needs_reference_refresh,
                "needs_enrichment": needs_enrichment,
                "question_type": after_q["question_type"],
                "chapter": after_q["chapter"],
                "lesson": after_q["lesson"],
                "course_id": after_q["course_id"],
                "expected_revision": after_exp["expected_revision"],
                "profile_revision": after_exp["profile_revision"],
                "content_digest": after_exp["content_digest"],
                "asset_hashes": after_exp["asset_hashes"],
                "answer_digest": after_exp["answer_digest"],
                "has_reference_answer": bool((after_exp.get("reference_answer_html") or "").strip()),
            }
        )

    return {
        "digest": apply_report.get("digest") or preview_report.get("digest"),
        "counts": {
            "total_in_zip": len(reconciled_items),
            "new": sum(1 for x in reconciled_items if x["is_new"]),
            "content_changed": sum(1 for x in reconciled_items if not x["is_new"] and x["content_changed"]),
            "answer_only_refresh": sum(1 for x in reconciled_items if x["needs_reference_refresh"]),
            "unchanged_skip": sum(1 for x in reconciled_items if not x["needs_enrichment"]),
            "protected_blockers": len(decision_blockers),
        },
        "items": reconciled_items,
        "decision_blockers": decision_blockers,
        "after_export_path": str((private_dir / "after_course_export.json").resolve()),
    }
