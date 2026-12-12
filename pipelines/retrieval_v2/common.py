"""Shared paths, atomic local artifacts, and native retrieval commands."""
import argparse
from contextlib import contextmanager, closing
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile

PIPE = Path(__file__).resolve().parent
PROJECT = PIPE.parents[1]
ROOT = Path(os.environ.get("RETRIEVAL_V2_ROOT") or (PROJECT / "qa/v2_full_2160")).resolve()
WORK = ROOT / "work"
TMP = WORK / "tmp"
TMP.mkdir(parents=True, exist_ok=True)
for key in ("TMP", "TEMP", "TMPDIR", "SQLITE_TMPDIR"):
    os.environ[key] = str(TMP)
tempfile.tempdir = str(TMP)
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
def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))

def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(path.suffix + f".{os.getpid()}.tmp")
    tmp.write_text(json.dumps(value, ensure_ascii=False, indent=2), encoding="utf8")
    tmp.replace(path)

def payload(entries, edges=False):
    return dict(format="math-bank-edges" if edges else "math-bank-retrieval",
                version=1 if edges else 2, entries=entries)

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def _native(cmd, ws, *args):
    result = subprocess.run([EXE, "retrieval", cmd, "--data-dir", ws, *args],
                            capture_output=True, text=True, encoding="utf8")
    if result.returncode:
        raise ValueError(f"{cmd}: {result.stderr or result.stdout}")
    try:
        report = json.loads(result.stdout)
    except ValueError:
        report = {"stdout":result.stdout}
    if "validate" in cmd and report.get("valid") is not True:
        raise ValueError(report)
    return report

def native(cmd, ws, *args):
    """The parser limits complete files to 16 MiB for profiles and 32 MiB for edges."""
    if "--sidecar" not in args:
        return _native(cmd,ws,*args)
    path = Path(args[args.index("--sidecar")+1])
    limit = (32 if cmd.startswith("edges-") else 16)*1024*1024
    if path.stat().st_size<=limit:
        return _native(cmd,ws,*args)
    return split_native(cmd,ws,path,limit)

def split_native(cmd,ws,path,limit):
    from collections import Counter
    doc = read(path)
    fields = ("source_key","source_scope","target_key","target_scope") if cmd.startswith("edges-") else ("source_key",)
    entries = doc["entries"]
    if len({tuple(e[f] for f in fields) for e in entries})!=len(entries):
        raise ValueError("Duplicate identities across input chunks")
    reports = []
    with tempfile.TemporaryDirectory(dir=TMP) as folder:
        target = Path(folder)/"input.json"
        def process(rows):
            target.write_bytes(json.dumps({**doc,"entries":rows},ensure_ascii=False,separators=(",",":")).encode("utf8"))
            if target.stat().st_size<=limit:
                reports.append(_native(cmd,ws,"--sidecar",target))
                return
            mid = len(rows)//2
            if not mid:
                raise ValueError("Single entry exceeds native parser byte limit")
            process(rows[:mid])
            process(rows[mid:])
        process(entries)
    if cmd.endswith("import"):
        return {key:sum(r[key] for r in reports) for key in ("applied","unchanged")}
    counts = Counter()
    for r in reports:
        counts.update(r.get("style_warning_counts",{}))
    return dict(valid=True,source_checked=all(r["source_checked"] for r in reports),
                entries=sum(r["entries"] for r in reports),native_chunks=len(reports),
                style_warning_counts=dict(counts),style_warnings=[w for r in reports for w in r.get("style_warnings",[])])

def checkpoint(ws):
    with closing(sqlite3.connect(ws/"bank.sqlite3")) as db:
        assert db.execute("pragma wal_checkpoint(truncate)").fetchone()[0] == 0
        assert db.execute("pragma journal_mode=delete").fetchone()[0] == "delete"
    for suffix in ("-wal","-shm"):
        assert not (ws/("bank.sqlite3"+suffix)).exists()

def native_file(cmd, ws, dest, *args):
    dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=TMP) as folder:
        tmp = Path(folder)/"result.json"
        native(cmd, ws, *args, "--output", tmp)
        data = read(tmp)
        tmp.replace(dest)
    return data

def cli():
    parser = argparse.ArgumentParser()
    parser.add_argument("--wave", choices=WAVES, required=True)
    return parser

def wave(name):
    assert name in WAVES
    return ROOT/"waves"/name

def exported():
    return {e["id"]: e for e in read(WORK/"exported_1668.json")["entries"]}

def shards(items, count):
    if count < 1:
        raise ValueError("shard count must be positive")
    return [items[i*len(items)//count:(i+1)*len(items)//count] for i in range(count)]

def render(paths, folder):
    if not paths:
        return
    folder.mkdir(parents=True, exist_ok=True)
    fonts = [Path("C:/Windows/Fonts")/f for f in ("times.ttf","timesi.ttf","timesbd.ttf","simsun.ttc")]
    with tempfile.TemporaryDirectory(dir=TMP) as stage:
        staging = Path(stage)
        listing = staging/"svg_list.json"
        write(listing,list(map(str,paths)))
        subprocess.run([SVG, listing, staging, *[f for f in fonts if f.is_file()]], check=True,
                       stdout=subprocess.DEVNULL)
        for path in paths:
            name = path.stem+".png"
            (staging/name).replace(folder/name)

@contextmanager
def lock(path):
    # Exclusive creation is atomic on Windows. Inspect PID before clearing a stale lock.
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("x", encoding="ascii") as handle:
        handle.write(str(os.getpid()))
    try:
        yield
    finally:
        path.unlink()
