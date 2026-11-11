import hashlib
import json
import re
from pathlib import Path
from zipfile import ZipFile

import fitz
from lxml import etree
from PIL import Image


ROOT = Path(__file__).resolve().parent
RESULTS = ROOT / "accepted"
NS = {
    "w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    "m": "http://schemas.openxmlformats.org/officeDocument/2006/math",
    "wp": "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
}
MM_PER_POINT = 25.4 / 72


def document_content(path):
    with ZipFile(path) as package:
        root = etree.fromstring(package.read("word/document.xml"))
        return {
            "text": root.xpath(".//w:t/text() | .//m:t/text()", namespaces=NS),
            "equations": len(root.xpath(".//m:oMath", namespaces=NS)),
            "image_instances": len(root.xpath(".//wp:extent", namespaces=NS)),
            "work_lines": root.xpath(".//w:spacing[@w:line='312']/@w:line", namespaces=NS),
            "media": {name: hashlib.sha256(package.read(name)).hexdigest()
                      for name in package.namelist() if name.startswith("word/media/")},
        }


def measure_pdf(path, preview_name):
    measured = []
    with fitz.open(path) as document:
        for index, page in enumerate(document):
            blocks = page.get_text("dict")["blocks"]
            ordered_lines = sorted([line for block in blocks for line in block.get("lines", [])],
                                   key=lambda line: (line["bbox"][1], line["bbox"][0]))
            lines = ["".join(span["text"] for span in line["spans"]).strip() for line in ordered_lines]
            questions = [int(match[1]) for line in lines
                         if (match := re.match(r"^(\d{1,2})\.\s", line))]
            body = fitz.Rect(17.5 / MM_PER_POINT, 16.5 / MM_PER_POINT,
                             page.rect.width - 17.5 / MM_PER_POINT,
                             page.rect.height - 15.5 / MM_PER_POINT)
            pixels = page.get_pixmap(matrix=fitz.Matrix(3, 3), colorspace=fitz.csGRAY, clip=body)
            image = Image.frombytes("L", (pixels.width, pixels.height), pixels.samples)
            ink = image.point(lambda value: 255 if value < 230 else 0).getbbox()
            measured.append({
                "page": index + 1,
                "questions": questions,
                "blank_mm": round((pixels.height - ink[3]) / 3 * MM_PER_POINT, 2),
                "pictures": sum(block["type"] == 1 for block in blocks),
            })
            if index < 2:
                page.get_pixmap(matrix=fitz.Matrix(1.45, 1.45), alpha=False).save(
                    RESULTS / f"{preview_name}-p{index + 1}.png")
    return measured


original = document_content(ROOT / "original-input.docx")
repaired = document_content(RESULTS / "service-exports/review-docx.docx")
assert original == repaired, "Question text, editable equations, image assets and working lines must match"
assert repaired["equations"] == 337 and repaired["image_instances"] == 16

word = measure_pdf(RESULTS / "wps-review/review-docx.pdf", "review-word")
native_pdf = measure_pdf(RESULTS / "service-exports/review-pdf.pdf", "review-native-pdf")
midterm = measure_pdf(RESULTS / "wps-midterm/midterm-docx.pdf", "midterm-word")
basket = measure_pdf(RESULTS / "wps-basket/review-basket.pdf", "review-basket")
for name, pages, expected in [("Word", word, 17), ("PDF", native_pdf, 17),
                               ("midterm", midterm, 25), ("basket", basket, 17)]:
    assert [number for page in pages for number in page["questions"]] == list(range(1, expected + 1)), name
assert word[0]["questions"] == list(range(1, 10))
assert word[1]["questions"][0] == 10 and len(word) == 3
assert word[0]["blank_mm"] < 13.29 and word[1]["blank_mm"] <= 17.3
assert len(midterm) == 4 and midterm[0]["questions"] == list(range(1, 9))
assert midterm[0]["blank_mm"] <= 5
print(json.dumps({"word": word, "native_pdf": native_pdf, "midterm": midterm,
                  "basket": basket, "content_preserved": True,
                  "source_sha256": hashlib.sha256((ROOT / "original-input.docx").read_bytes()).hexdigest()},
                 ensure_ascii=False, indent=2))
