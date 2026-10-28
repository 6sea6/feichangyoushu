"""Check that preview changed neither question data nor the input package."""
import hashlib
import json
import sqlite3

from prepare_snapshot import package, root, signature, source, target

proof = json.loads((root / "input-proof.json").read_text(encoding="utf-8"))
with sqlite3.connect(target.as_uri() + "?mode=ro", uri=True) as connection:
    assert signature(connection) == proof["tables"], "Preview modified copied content or personal data"
with sqlite3.connect(source.as_uri() + "?mode=ro", uri=True) as connection:
    assert signature(connection) == proof["tables"], "Source content changed during verification"
with package.open("rb") as stream:
    assert hashlib.file_digest(stream, "sha256").hexdigest() == proof["package_sha256"]
result = {"copied_question_and_personal_tables_unchanged": True, "source_question_and_personal_tables_unchanged": True,
          "input_zip_unchanged": True, "tables_checked": list(proof["tables"])}
(root / "integrity-result.json").write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(result))
