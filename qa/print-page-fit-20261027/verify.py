import hashlib
import json
import sqlite3
import zipfile
from pathlib import Path

import pdfplumber
from lxml import etree as E
from prepare import ROOT, PROJECT, SOURCE, ORIGINAL, table_signatures

OUTPUT = PROJECT / "成果/页尾紧凑排版-20261027"
proof = json.loads((ROOT / "input-proof.json").read_text(encoding="utf-8"))
NS = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
      "m": "http://schemas.openxmlformats.org/officeDocument/2006/math",
      "wp": "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"}


def inspect(path):
    with zipfile.ZipFile(path) as z:
        tree = E.fromstring(z.read("word/document.xml"))
        body = tree.find("w:body", NS)
        text = body.xpath(".//w:t/text()|.//m:t/text()", namespaces=NS)
        images = {n: hashlib.sha256(z.read(n)).hexdigest() for n in z.namelist() if n.startswith("word/media/")}
        sizes = [(int(e.get("cx")), int(e.get("cy"))) for e in body.xpath(".//wp:extent", namespaces=NS)]
        spaces = [E.tostring(p) for p in body.xpath("./w:p[w:pPr/w:spacing[@w:lineRule='exact' and number(@w:line)>100]]", namespaces=NS)]
        return text, images, sizes, spaces


before = inspect(ORIGINAL)
after = inspect(OUTPUT / "第5周周末作业.docx")
assert before[0] == after[0], "Question or caption text changed"
assert before[1] == after[1], "Managed picture bytes changed"
assert before[2] == after[2], "This real sample should not require resizing"
assert before[3] == after[3], "Explicit answer whitespace changed"
assert hashlib.sha256(ORIGINAL.read_bytes()).hexdigest() == proof["docx_sha256"]
with sqlite3.connect((SOURCE / "bank.sqlite3").as_uri() + "?mode=ro", uri=True) as source:
    assert table_signatures(source) == proof["tables"], "Source library changed during verification"
word = json.loads((ROOT / "word-confirmed-evidence.json").read_text(encoding="utf-8-sig"))
assert hashlib.sha256((OUTPUT / "第5周周末作业.docx").read_bytes()).hexdigest().upper() == word["source_sha256"]
assert word["actual_host"] == "WPS Office"
captions = [c for c in word["captions"] if any(f"第{i}题" in c["text"] for i in range(13, 17))]
assert len(captions) == 4 and {c["page"] for c in captions} == {2}
assert max(c["y"] for c in captions) - min(c["y"] for c in captions) < 0.75
counts = []
for path in (ROOT / "word-confirmed.pdf", OUTPUT / "第5周周末作业.pdf"):
    with pdfplumber.open(path) as pdf:
        count = sum(len(page.images) for page in pdf.pages)
        assert count == 27
        for page in pdf.pages:
            for image in page.images:
                assert image["x0"] >= 17.5 * 72 / 25.4 - 1
                assert image["x1"] <= page.width - 17.5 * 72 / 25.4 + 1
                assert image["top"] >= 16.5 * 72 / 25.4 - 1
                assert image["bottom"] <= page.height - 15.5 * 72 / 25.4 + 1
        counts.append({"file": str(path), "pages": len(pdf.pages), "images": count})
result = {"word_and_pdf": counts, "question_and_caption_text_unchanged": True,
          "all_27_picture_bytes_and_dimensions_unchanged": True, "answer_whitespace_unchanged": True,
          "user_docx_and_source_tables_unchanged": True, "captions_13_to_16_same_page_aligned": True,
          "renderer": word["actual_host"], "scope": "26-question independent copy; no full-library import or print"}
(ROOT / "verification.json").write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(result, ensure_ascii=False))
