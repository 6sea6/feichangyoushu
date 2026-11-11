"""Read-only checks for three reviewed classification corrections."""
import hashlib
import json
import re
import sqlite3
from collections import Counter
from pathlib import Path
from zipfile import ZipFile

import fitz
from lxml import etree

ROOT = Path(__file__).resolve().parent
NS = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
      "m": "http://schemas.openxmlformats.org/officeDocument/2006/math",
      "wp": "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"}


def word(path):
    with ZipFile(path) as z:
        xml = etree.fromstring(z.read("word/document.xml"))
        text = "".join(xml.xpath(".//w:t/text()|.//m:t/text()", namespaces=NS))
        # Blank-space rendering and captions intentionally follow corrected type.
        text = re.sub(r"第\s*\d+\s*题", "", text)
        return {"text": re.sub(r"[\s_]+", "", text),
                "equations": len(xml.xpath(".//m:oMath", namespaces=NS)),
                "pictures": len(xml.xpath(".//wp:extent", namespaces=NS)),
                "answer_lines": len(xml.xpath(".//w:spacing[@w:line='312']", namespaces=NS)),
                "media": Counter(hashlib.sha256(z.read(n)).hexdigest()
                                 for n in z.namelist() if n.startswith("word/media/"))}


before = word(ROOT / "original-input.docx")
after = word(ROOT / "service-exports/axis-docx.docx")
assert all(before[k] == after[k] for k in ["text", "equations", "pictures", "media"])
assert before["answer_lines"] == 8 and after["answer_lines"] == 2
assert after["pictures"] == 22
layout = json.loads((ROOT / "diagnostics/axis-docx/question-layout.json").read_text(encoding="utf-8"))
expected = ["fill", "fill", "choice", "choice", "fill", "solution", "choice", "fill", "solution", "choice", "solution"]
assert [q["kind"] for q in layout] == expected
assert all(layout[i]["answer_lines"] == 0 for i in [0, 1, 4])
assert [layout[i]["answer_lines"] for i in [8, 10]] == [1, 1]

pages = {}
for key, path in [("wps", ROOT / "wps/axis-docx.pdf"),
                  ("native_pdf", ROOT / "service-exports/axis-pdf.pdf"),
                  ("wps_basket", ROOT / "wps-basket/axis-basket.pdf")]:
    with fitz.open(path) as doc:
        pages[key] = len(doc)
        found = []
        for page in doc:
            lines = sorted([line for b in page.get_text("dict")["blocks"] for line in b.get("lines", [])],
                           key=lambda line: (line["bbox"][1], line["bbox"][0]))
            for line in lines:
                value = "".join(s["text"] for s in line["spans"]).strip()
                if match := re.match(r"^(\d{1,2})\.\s", value): found.append(int(match[1]))
        assert found == list(range(1, 12)), (key, found)
        assert len(doc) == 2

skill = Path(r"C:\Users\MSI-NB\.codex\skills\create-math-data-package")
assert "references/workflow.md#按作答形式复核题型" in (skill / "SKILL.md").read_text(encoding="utf-8")
assert "### 按作答形式复核题型" in (skill / "references/workflow.md").read_text(encoding="utf-8")
report = {"corrected_positions": [1, 2, 5], "effective_type": "填空题",
          "pages": pages, "pictures_preserved": 22, "question_content_preserved": True,
          "extra_answer_lines_removed": 6, "real_solution_answer_lines_preserved": 2,
          "scope": "three reviewed records; all other question payload fields unchanged in isolated QA"}
(ROOT / "verification.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(report, ensure_ascii=False, indent=2))
