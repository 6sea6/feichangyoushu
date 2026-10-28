import hashlib
import json
import sqlite3
import zipfile
from pathlib import Path
from lxml import etree as E

ROOT = Path(__file__).resolve().parent
PROJECT = ROOT.parents[1]
ORIGINAL = Path(r"D:\实验\wen\第9周周末作业.docx")
NS = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
      "wp": "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"}

with zipfile.ZipFile(ORIGINAL) as z:
    tree = E.fromstring(z.read("word/document.xml"))
    tables = []
    for table in tree.xpath("./w:body/w:tbl", namespaces=NS):
        pictures = table.xpath(".//wp:extent", namespaces=NS)
        if not pictures:
            continue
        tables.append({"pictures": len(pictures), "width": table.xpath("./w:tblPr/w:tblW/@w:w", namespaces=NS),
                       "rows": len(table.findall("w:tr", NS)),
                       "align": table.xpath("./w:tblPr/w:jc/@w:val", namespaces=NS),
                       "text": table.xpath(".//w:t/text()", namespaces=NS),
                       "sizes_mm": [[round(int(p.get(a)) / 36000, 3) for a in ("cx", "cy")] for p in pictures]})
    proof = {"sha256": hashlib.sha256(ORIGINAL.read_bytes()).hexdigest(), "tables": tables}
    (ROOT / "original-structure.json").write_text(json.dumps(proof, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(tables[:4], ensure_ascii=True))
with sqlite3.connect((PROJECT / "dev-runtime/test-data/workspace/bank.sqlite3").as_uri() + "?mode=ro", uri=True) as db:
    matches = db.execute("SELECT json_extract(payload,'$.lesson'),count(*) FROM questions WHERE json_extract(payload,'$.lesson') LIKE ? GROUP BY 1", ("%第9周%",)).fetchall()
    print(json.dumps(matches, ensure_ascii=True))
