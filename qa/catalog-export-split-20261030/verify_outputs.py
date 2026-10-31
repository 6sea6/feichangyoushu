from pathlib import Path
from zipfile import ZipFile
import json
import fitz
from lxml import etree
from PIL import Image, ImageDraw

root = Path(__file__).resolve().parent
report = json.loads((root / 'result.json').read_text(encoding='utf-8-sig'))
exports = report['exports']
assert exports['html']['questions'] == 4
html = Path(exports['html']['saved_path']).read_text(encoding='utf-8')
assert all(title in html for title in ('合成练习甲', '合成练习乙'))
tiles = []
proof = {'html_files': 1, 'docx_files': 2, 'pdf_files': 2, 'papers': []}
for index, (title, other) in enumerate((('合成练习甲', '合成练习乙'), ('合成练习乙', '合成练习甲'))):
    assert len(exports['docx']['files']) == len(exports['pdf']['files']) == 2
    docx = exports['docx']['files'][index]
    pdf = exports['pdf']['files'][index]
    assert docx['questions'] == pdf['questions'] == 2
    with ZipFile(docx['saved_path']) as z:
        doc = etree.fromstring(z.read('word/document.xml'))
        text = ''.join(doc.itertext())
        assert title in text and other not in text
        assert len(doc.findall('.//{http://schemas.openxmlformats.org/officeDocument/2006/math}oMath')) == 2
    paths = [('PDF', Path(pdf['saved_path'])), ('Word/WPS', root / 'review' / ('a' if index == 0 else 'b') / 'word.pdf')]
    for kind, path in paths:
        with fitz.open(path) as d:
            assert len(d) == 1
            text = d[0].get_text()
            assert title in text and other not in text
            assert '1.' in text and '2.' in text
            pix = d[0].get_pixmap(matrix=fitz.Matrix(0.85, 0.85), alpha=False)
            tile = Image.new('RGB', (pix.width, pix.height + 26), 'white')
            tile.paste(Image.frombytes('RGB', (pix.width, pix.height), pix.samples), (0, 26))
            ImageDraw.Draw(tile).text((10, 6), f'{index + 1} / {kind}', fill='black')
            tiles.append(tile)
    proof['papers'].append({'title': title, 'questions': 2, 'pdf_pages': 1, 'word_pages': 1, 'editable_math': 2})
canvas = Image.new('RGB', (tiles[0].width * 2, tiles[0].height * 2), '#dddddd')
for i, tile in enumerate(tiles):
    canvas.paste(tile, ((i % 2) * tile.width, (i // 2) * tile.height))
canvas.save(root / 'review' / 'contact.png')
(root / 'verified.json').write_text(json.dumps(proof, ensure_ascii=False, indent=2), encoding='utf-8')
print(json.dumps(proof, ensure_ascii=False))
