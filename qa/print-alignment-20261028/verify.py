import hashlib
import json
import sqlite3
import zipfile
from pathlib import Path

import pdfplumber
from lxml import etree as E
from prepare import ROOT, PROJECT, SOURCE, ORIGINAL, table_signatures

OUTPUT = PROJECT / "成果/图片对齐修正-20261028"
NS = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
      "m": "http://schemas.openxmlformats.org/officeDocument/2006/math",
      "wp": "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"}
PT_MM = 72 / 25.4

def inspect(path):
    with zipfile.ZipFile(path) as z:
        body = E.fromstring(z.read("word/document.xml")).find("w:body", NS)
        text = body.xpath(".//w:t/text()|.//m:t/text()", namespaces=NS)
        images = {n: hashlib.sha256(z.read(n)).hexdigest() for n in z.namelist() if n.startswith("word/media/")}
        sizes = [(int(e.get("cx")), int(e.get("cy"))) for e in body.xpath(".//wp:extent", namespaces=NS)]
        spaces = [E.tostring(p) for p in body.xpath("./w:p[w:pPr/w:spacing[@w:lineRule='exact' and number(@w:line)>100]]", namespaces=NS)]
        return text, images, sizes, spaces

proof = json.loads((ROOT / "input-proof.json").read_text(encoding="utf-8"))
before, after = inspect(ORIGINAL), inspect(OUTPUT / "第9周周末作业.docx")
assert before == after, "Content, picture bytes/dimensions or answer whitespace changed"
assert len(after[2]) == 18
assert hashlib.sha256(ORIGINAL.read_bytes()).hexdigest() == proof["docx_sha256"]
with sqlite3.connect((SOURCE / "bank.sqlite3").as_uri() + "?mode=ro", uri=True) as db:
    assert table_signatures(db) == proof["tables"]
evidence = json.loads((ROOT / "word-confirmed-evidence.json").read_text(encoding="utf-8-sig"))
assert evidence["source_sha256"] == hashlib.sha256((OUTPUT / "第9周周末作业.docx").read_bytes()).hexdigest().upper()
assert evidence["actual_host"] == "WPS Office"
results = []
for file in (ROOT / "word-confirmed.pdf", OUTPUT / "第9周周末作业.pdf"):
    with pdfplumber.open(file) as pdf:
        pictures = [(i + 1, image) for i, page in enumerate(pdf.pages) for image in page.images]
        assert len(pictures) == 18
        choices = [p[1] for p in pictures[:4]]
        assert {p[0] for p in pictures[:4]} == {1}
        centers_y = [(p["top"] + p["bottom"]) / 2 for p in choices]
        centers_x = [(p["x0"] + p["x1"]) / 2 for p in choices]
        assert max(centers_y) - min(centers_y) < .75, "Unequal option images are not vertically centered"
        for i, center in enumerate(centers_x):
            assert abs(center - (17.5 + 43.75 * (i + .5)) * PT_MM) < .75, "Option image is not horizontally centered in its column"
        bottom = max(p["bottom"] for p in choices)
        labels = [word for word in pdf.pages[0].extract_words() if word["text"] in "ABCD" and len(word["text"]) == 1 and bottom < word["top"] < bottom + 18]
        assert len(labels) == 4 and {word["text"] for word in labels} == set("ABCD")
        assert max(word["top"] for word in labels) - min(word["top"] for word in labels) < .75
        group = pictures[-2:]
        assert group[0][0] == group[1][0], "The two last solution diagrams separated"
        assert abs(group[1][1]["x1"] - (210 - 17.5) * PT_MM) < .75, "Bottom solution group does not end at the right margin"
        gap = group[1][1]["x0"] - group[0][1]["x1"]
        assert abs(gap - 4 * PT_MM) < .75, "Bottom solution group still uses page-wide distributed slots"
        for i, picture in pictures:
            page = pdf.pages[i - 1]
            assert picture["x0"] >= 17.5 * PT_MM - 1
            assert picture["x1"] <= page.width - 17.5 * PT_MM + 1
            assert picture["top"] >= 16.5 * PT_MM - 1
            assert picture["bottom"] <= page.height - 15.5 * PT_MM + 1
        results.append({"file": str(file), "pages": len(pdf.pages), "images": len(pictures), "option_center_y_spread_pt": max(centers_y) - min(centers_y), "option_labels_aligned": True, "last_solution_group_gap_mm": gap / PT_MM, "last_solution_group_right_aligned": True})
result = {"question_formula_caption_text_unchanged": True, "all_18_picture_bytes_and_dimensions_unchanged": True, "answer_whitespace_unchanged": True, "source_docx_and_library_tables_unchanged": True, "rendered": results, "scope": "25-question independent copy; no whole-library import or print", "docx_renderer": "WPS Office"}
(ROOT / "verification.json").write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(result, ensure_ascii=True))
