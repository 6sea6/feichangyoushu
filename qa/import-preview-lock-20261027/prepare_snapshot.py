"""Read-only snapshot for the opt-in native preview regression; never apply."""
import hashlib
import json
import sqlite3
from pathlib import Path

root = Path(__file__).resolve().parent
project = root.parents[1]
source = project / "dev-runtime/test-data/workspace/bank.sqlite3"
target = root / "snapshot/workspace/bank.sqlite3"
package = Path(r"D:\实验\wen\全部题库.zip")
tables = ("questions", "baskets", "snapshots", "mistakes", "settings", "datasets")


def signature(connection):
    result = {}
    for table in tables:
        digest = hashlib.sha256()
        count = 0
        for row in connection.execute(f"SELECT * FROM {table} ORDER BY rowid"):
            digest.update(json.dumps(row, ensure_ascii=False).encode("utf-8"))
            count += 1
        result[table] = {"count": count, "sha256": digest.hexdigest()}
    return result


if __name__ == "__main__":
    target.parent.mkdir(parents=True, exist_ok=False)
    with sqlite3.connect(source.as_uri() + "?mode=ro", uri=True) as original:
        with sqlite3.connect(target) as copied:
            original.backup(copied)
            baseline = signature(copied)
    with package.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    proof = {"source": str(source), "package": str(package), "package_bytes": package.stat().st_size,
             "package_sha256": digest, "tables": baseline, "source_opened_read_only": True}
    (root / "input-proof.json").write_text(json.dumps(proof, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"snapshot_questions": baseline["questions"]["count"], "package_bytes": proof["package_bytes"]}))
