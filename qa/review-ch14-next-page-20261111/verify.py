"""Read-only content and rendered-output checks for the continuation recovery."""
import hashlib
import json
import re
import sqlite3
from collections import Counter
from pathlib import Path
from zipfile import ZipFile

import fitz
from lxml import etree
from PIL import Image

ROOT = Path(__file__).resolve().parent
FINAL = ROOT / "verified"
OLD = ROOT.parent / "review-ch14-tail-fix-20261111"
NS = {
    "w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    "m": "http://schemas.openxmlformats.org/officeDocument/2006/math",
    "wp": "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
}
MM_PT = 25.4 / 72


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def content(path):
    with ZipFile(path) as package:
        xml = etree.fromstring(package.read("word/document.xml"))
        text = []
        for p in xml.xpath(".//w:p", namespaces=NS):
            value = "".join(p.xpath(".//w:t/text() | .//m:t/text()", namespaces=NS))
            # Captions follow their pictures when a shared row is regrouped.
            if not re.fullmatch(r"第\s*\d+\s*题", value):
                text.append(value)
        return {
            "text": "".join(text),
            "equations": len(xml.xpath(".//m:oMath", namespaces=NS)),
            "images": len(xml.xpath(".//wp:extent", namespaces=NS)),
            "work_lines": xml.xpath(".//w:spacing[@w:line='312']/@w:line", namespaces=NS),
            "media": Counter(hashlib.sha256(package.read(name)).hexdigest()
                             for name in package.namelist() if name.startswith("word/media/")),
        }


def measure(path, preview):
    result = []
    with fitz.open(path) as doc:
        for index, page in enumerate(doc):
            blocks = page.get_text("dict")["blocks"]
            lines = sorted([line for block in blocks for line in block.get("lines", [])],
                           key=lambda line: (line["bbox"][1], line["bbox"][0]))
            questions = []
            for line in lines:
                value = "".join(span["text"] for span in line["spans"]).strip()
                if match := re.match(r"^(\d{1,2})\.\s", value):
                    questions.append(int(match[1]))
            body = fitz.Rect(17.5 / MM_PT, 16.5 / MM_PT,
                             page.rect.width - 17.5 / MM_PT, page.rect.height - 15.5 / MM_PT)
            pixels = page.get_pixmap(matrix=fitz.Matrix(3, 3), colorspace=fitz.csGRAY, clip=body)
            image = Image.frombytes("L", (pixels.width, pixels.height), pixels.samples)
            ink = image.point(lambda value: 255 if value < 230 else 0).getbbox()
            result.append({"page": index + 1, "questions": questions,
                           "blank_mm": round((pixels.height - ink[3]) / 3 * MM_PT, 2),
                           "image_blocks": sum(block["type"] == 1 for block in blocks)})
            if index < 2:
                page.get_pixmap(matrix=fitz.Matrix(1.45, 1.45), alpha=False).save(
                    FINAL / f"{preview}-p{index + 1}.png")
    return result


def rows(path):
    with sqlite3.connect(f"file:{path.as_posix()}?mode=ro", uri=True) as connection:
        return connection.execute("SELECT id,source_key,payload FROM questions ORDER BY id").fetchall()


source = OLD / "original-input.docx"
actual_source = Path(r"D:\实验\wen\目前\复习专题 第14章 全等三角形.docx")
original = content(source)
new = content(FINAL / "service-exports/review-docx.docx")
assert new == original, "Editable question content, media bytes and answer budgets must remain"
assert new["equations"] == 337 and new["images"] == 16 and len(new["work_lines"]) == 7
assert sha(actual_source) == sha(source) == "731f7f4168e82fd7d733f9ed23e3f55a9c0e2eBC12C871A7DC721ACED47DFBAF".lower()
assert rows(FINAL / "workspace/bank.sqlite3") == rows(OLD / "accepted/workspace/bank.sqlite3")

word = measure(FINAL / "wps-review/review-docx.pdf", "word")
native = measure(FINAL / "service-exports/review-pdf.pdf", "native")
midterm = measure(FINAL / "wps-midterm/midterm-docx.pdf", "midterm")
for pages, total in [(word, 17), (native, 17), (midterm, 25)]:
    assert [q for page in pages for q in page["questions"]] == list(range(1, total + 1))
assert len(word) == 2 and word[0]["questions"] == list(range(1, 11))
assert word[1]["questions"] == list(range(11, 18)) and word[0]["blank_mm"] <= 5
assert sum(page["image_blocks"] for page in word) == 16
assert len(midterm) == 4 and midterm[0]["questions"] == list(range(1, 9))
assert midterm[0]["blank_mm"] <= 5

for name in ["review", "midterm"]:
    render = json.loads((FINAL / f"wps-{name}" / f"{name}-docx.render.json").read_text(encoding="utf-8-sig"))
    exported = FINAL / f"service-exports/{name}-docx.docx"
    assert sha(exported).upper() == render["source_sha256_after"].upper(), "WPS must render the final export"

report = {"word": word, "native_pdf": native, "midterm": midterm,
          "editable_equations": new["equations"], "pictures": new["images"],
          "answer_lines": len(new["work_lines"]), "question_payloads_unchanged": True,
          "original_unchanged": True, "export_sha256": sha(FINAL / "service-exports/review-docx.docx")}
(FINAL / "verification.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(report, ensure_ascii=False, indent=2))
