"""Update only the expected internal alignment marker on generated bottom rows."""
import difflib
import json
import re
from pathlib import Path

root = Path(__file__).resolve().parents[2]
path = root / "crates/core/src/print_rules/fixtures/legacy_rules.json"
before = path.read_text(encoding="utf-8")
data = json.loads(before)
changed = 0
for case in data["figure_flow"]:
    question = case["question"]
    if question.get("question_type", question.get("type")) not in ("解答题", "综合题"):
        continue
    if "side-figure-panel" in case["expected"]:
        continue
    case["expected"], count = re.subn(r'(<div class="print-figure-line" data-print-width-mm="[^"]+")(?=>)', r'\1 data-print-align="right"', case["expected"])
    changed += count
after = json.dumps(data, ensure_ascii=False, indent=2) + "\n"
assert changed > 0
backup = root / ".build/print-alignment-legacy-before.json"
if backup.exists():
    raise RuntimeError("Fixture backup already exists")
backup.write_text(before, encoding="utf-8")
path.write_text(after, encoding="utf-8")
print(f"Updated {changed} expected bottom-row markers")
for line in list(difflib.unified_diff(before.splitlines(), after.splitlines(), n=1))[:27]:
    print(line.encode("ascii", "backslashreplace").decode())
