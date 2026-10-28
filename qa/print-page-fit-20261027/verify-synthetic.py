import json
import hashlib
import sys
from pathlib import Path

import pdfplumber

root = Path(__file__).resolve().parent
suffix = sys.argv[1] if len(sys.argv) > 1 else ""
native = suffix.startswith("native")
for name in ("spacing", "scaled"):
    evidence = json.loads((root / (f"native-{name}{suffix[6:]}-evidence.json" if native else f"synthetic-{name}{suffix}-evidence.json")).read_text(encoding="utf-8-sig"))
    folder = root / ("synthetic-native" if native else "synthetic")
    assert hashlib.sha256((folder / f"{name}.docx").read_bytes()).hexdigest().upper() == evidence["source_sha256"]
    assert evidence["pages"] == 1, (name, "Word produced an empty trailing page")
    assert [p["page"] for p in evidence["pictures"]] == [1, 1, 1], (name, "WPS pushed the recovered image row to another page")
    with pdfplumber.open(folder / f"{name}.pdf") as pdf:
        assert len(pdf.pages) == 1, (name, "Print PDF did not keep the recovered row on its page")
        assert len(pdf.pages[0].images) == 3
print("PASS actual WPS and print PDF: compact-only and bounded-scale image rows stay on page 1")
