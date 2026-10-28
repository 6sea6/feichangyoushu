"""Build a disposable selected workspace from a read-only online backup."""
import hashlib
import json
import re
import shutil
import sqlite3
from pathlib import Path

ROOT = Path(__file__).resolve().parent
PROJECT = ROOT.parents[1]
SOURCE = PROJECT / "dev-runtime/test-data/workspace"
WORK = ROOT / "selected-workspace-verified"
ORIGINAL = Path(r"D:\实验\wen\第5周周末作业.docx")


def table_signatures(db):
    result = {}
    for table in ("questions", "baskets", "snapshots", "mistakes", "settings", "datasets"):
        digest = hashlib.sha256()
        for row in db.execute(f"SELECT * FROM {table} ORDER BY rowid"):
            digest.update(json.dumps(row, ensure_ascii=False).encode())
        result[table] = digest.hexdigest()
    return result


if __name__ == "__main__":
    WORK.mkdir(exist_ok=False)
    with sqlite3.connect((SOURCE / "bank.sqlite3").as_uri() + "?mode=ro", uri=True) as source:
        baseline = table_signatures(source)
        with sqlite3.connect(WORK / "bank.sqlite3") as db:
            source.backup(db)
            selected = [(i, p) for i, p in db.execute("SELECT id,payload FROM questions ORDER BY id")
                        if json.loads(p).get("lesson") == "第5周周末作业"]
            assert len(selected) == 26
            ids = [i for i, _ in selected]
            keep = ",".join("?" for _ in ids)
            db.execute(f"DELETE FROM questions WHERE id NOT IN ({keep})", ids)
            for table in ("question_index", "question_knowledge", "question_methods", "question_catalog"):
                db.execute(f"DELETE FROM {table} WHERE question_id NOT IN ({keep})", ids)
            for table in ("baskets", "snapshots", "mistakes", "jobs"):
                db.execute(f"DELETE FROM {table}")
            db.commit()
            lessons = {(json.loads(p).get("course_id"), json.loads(p).get("source_lesson")) for _, p in selected}
            # Immutable files may be shared safely only by copying their bytes.
            files = set(re.findall(r"assets/[a-f0-9]{64}\.[a-z]+", "".join(p for _, p in selected)))
            for (payload,) in db.execute("SELECT payload FROM datasets"):
                course = json.loads(payload)
                for original in course.get("originals", []):
                    if any((course["id"], lesson) in lessons for lesson in original.get("lesson_ids", [])):
                        files.add(original["stored_file"])
            for name in sorted(files):
                target = WORK / name
                target.parent.mkdir(exist_ok=True)
                shutil.copyfile(SOURCE / name, target)
            assert db.execute("SELECT id,payload FROM questions ORDER BY id").fetchall() == selected
    proof = {"tables": baseline, "docx_sha256": hashlib.sha256(ORIGINAL.read_bytes()).hexdigest(),
             "questions": len(selected), "copied_files": len(files), "source_opened_read_only": True,
             "selected_payload_sha256": hashlib.sha256(json.dumps(selected, ensure_ascii=False).encode()).hexdigest()}
    (ROOT / "input-proof.json").write_text(json.dumps(proof, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"questions": len(selected), "files": len(files)}))
