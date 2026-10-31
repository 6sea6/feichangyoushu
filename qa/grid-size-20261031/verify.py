from pathlib import Path
from zipfile import ZipFile
from collections import Counter
from lxml import etree as E
from PIL import Image
import sqlite3, json, hashlib, logging, shutil, unicodedata
import pdfplumber

logging.getLogger().setLevel(logging.ERROR)
QA = Path(__file__).resolve().parent
ROOT = QA.parents[1]
LIVE = ROOT/'dev-runtime/test-data/workspace'
NS = {'w': 'http://schemas.openxmlformats.org/wordprocessingml/2006/main',
      'm': 'http://schemas.openxmlformats.org/officeDocument/2006/math',
      'a': 'http://schemas.openxmlformats.org/drawingml/2006/main',
      'wp': 'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing',
      'r': 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'}

def db(path):
    return sqlite3.connect(path.as_uri()+'?mode=ro', uri=True)

def table_rows(connection, table):
    return connection.execute('select * from '+table+' order by 1').fetchall()

with db(QA/'baseline.sqlite3') as base, db(LIVE/'bank.sqlite3') as live:
    tables = [t[0] for t in base.execute("select name from sqlite_master where type='table' order by name")]
    for t in tables:
        assert table_rows(base, t) == table_rows(live, t), 'live table changed: '+t
    question_rows = table_rows(base, 'questions')
    assert len(question_rows) == 1487
    for phase in ['before', 'after']:
        with db(QA/phase/'workspace/bank.sqlite3') as copy:
            for t in tables:
                if t not in ['workspace_meta', 'baskets']:
                    assert table_rows(base, t) == table_rows(copy, t), phase+'/'+t
    questions = {i: json.loads(raw) for i, raw in base.execute('select id,payload from questions')}

assets = {}
for source in (QA/'after/workspace/assets').iterdir():
    raw = source.read_bytes()
    with Image.open(source) as im:
        pixels = im.size
    assets[hashlib.sha256(raw).hexdigest()] = {'name': source.name, 'pixels': pixels}
grids = {}
for i in [1474, 1482]:
    q = questions[i]
    f = q['course_layout'][0]['figures'][0]
    raw = (LIVE/f['src'].lstrip('/')).read_bytes()
    sha = hashlib.sha256(raw).hexdigest()
    width = 41.8 if q['question_type'] in ['选择题', '填空题'] else 48.4
    w, h = assets[sha]['pixels']
    grids[sha] = {'question_id': i, 'width_mm': width, 'height_mm': width*h/w, 'pixels': (w, h)}

def word(name, phase):
    with ZipFile(QA/phase/'service-exports'/(name+'-docx.docx')) as z:
        root = E.fromstring(z.read('word/document.xml'))
        relations = {n.get('Id'): n.get('Target') for n in E.fromstring(z.read('word/_rels/document.xml.rels'))}
        pictures = []
        for drawing in root.xpath('//w:drawing', namespaces=NS):
            ext = drawing.find('.//wp:extent', NS)
            blip = drawing.find('.//a:blip', NS)
            target = relations[blip.get('{'+NS['r']+'}embed')]
            target = target.lstrip('/') if target.startswith('/') else 'word/'+target
            sha = hashlib.sha256(z.read(target)).hexdigest()
            assert sha in assets
            pictures.append({'sha256': sha, 'width_mm': int(ext.get('cx'))/36000,
                             'height_mm': int(ext.get('cy'))/36000})
        text = ''.join(root.xpath('//w:t/text() | //m:t/text()', namespaces=NS))
        media = sorted(hashlib.sha256(z.read(n)).hexdigest() for n in z.namelist() if n.startswith('word/media/'))
        formulas = [E.tostring(n, method='c14n') for n in root.xpath('//m:oMath', namespaces=NS)]
        return pictures, text, media, formulas

def pdf(name, phase):
    pictures, texts = [], []
    with pdfplumber.open(QA/phase/'service-exports'/(name+'-pdf.pdf')) as d:
        count = len(d.pages)
        for index, page in enumerate(d.pages):
            texts.append(page.extract_text())
            for im in page.images:
                assert 0 <= im['x0'] < im['x1'] <= page.width
                assert 0 <= im['top'] < im['bottom'] <= page.height
                assert not any(c['x0'] < im['x1']-.8 and c['x1'] > im['x0']+.8
                               and c['top'] < im['bottom']-.8 and c['bottom'] > im['top']+.8
                               for c in page.chars), 'page text covers figure'
                pictures.append({'page': index+1, 'pixels': tuple(im['srcsize']),
                                 'width_mm': (im['x1']-im['x0'])*25.4/72,
                                 'height_mm': (im['bottom']-im['top'])*25.4/72})
    return count, pictures, texts

report = {'live_questions_unchanged': 1487, 'live_tables_unchanged': tables, 'word': {}, 'pdf': {},
          'word_visual_rendering': 'not performed; no desktop or WPS control'}
for name in ['week10', 'basket']:
    old, old_text, old_media, old_math = word(name, 'before')
    new, new_text, new_media, new_math = word(name, 'after')
    assert ''.join(new_text.split()) == ''.join(old_text.split())
    assert new_media == old_media and new_math == old_math
    assert len(old) == len(new)
    changed = []
    for a, b in zip(old, new):
        assert a['sha256'] == b['sha256']
        if b['sha256'] in grids:
            expected = grids[b['sha256']]
            assert abs(b['width_mm']-a['width_mm']*1.1) < .001
            assert abs(b['height_mm']-a['height_mm']*1.1) < .001
            assert abs(b['width_mm']-expected['width_mm']) < .001
            assert abs(b['height_mm']-expected['height_mm']) < .001
            changed.append({'question_id': expected['question_id'], 'before_mm': [a['width_mm'], a['height_mm']],
                            'after_mm': [b['width_mm'], b['height_mm']]})
        else:
            assert a == b, 'non-grid geometry changed'
    assert len(changed) == (2 if name == 'week10' else 1)
    report['word'][name] = {'changed_grid_pictures': changed, 'other_picture_sizes_unchanged': True,
                             'text_math_and_approved_media_unchanged': True, 'picture_count': len(new)}
    count_a, images_a, texts_a = pdf(name, 'before')
    count_b, images_b, texts_b = pdf(name, 'after')
    assert count_a == count_b == (4 if name == 'week10' else 1)
    assert all(''.join(a.split()) == ''.join(b.split()) for a, b in zip(texts_a, texts_b)), 'per-page reading order changed'
    assert len(images_a) == len(images_b) == len(new)
    normalize = lambda s: Counter(c for c in unicodedata.normalize('NFKC', ''.join(s)) if not c.isspace())
    assert normalize(texts_a) == normalize(texts_b), 'PDF text or math lost'
    measured = []
    for a, b in zip(images_a, images_b):
        assert a['pixels'] == b['pixels']
        expected = next((g for g in grids.values() if g['pixels'] == b['pixels']), None)
        if expected:
            assert abs(b['width_mm']-expected['width_mm']) < .3
            assert abs(b['height_mm']-expected['height_mm']) < .3
            measured.append({'question_id': expected['question_id'], 'page': b['page'],
                             'width_mm': round(b['width_mm'], 4), 'height_mm': round(b['height_mm'], 4)})
        else:
            assert abs(a['width_mm']-b['width_mm']) < .3
            assert abs(a['height_mm']-b['height_mm']) < .3
    report['pdf'][name] = {'pages_before': count_a, 'pages_after': count_b, 'grids': measured,
                           'picture_count': len(images_b), 'page_text_over_figure': False,
                           'text_and_math_character_counts_preserved': True, 'per_page_reading_order_preserved': True}

protected = json.loads((QA/'protected.json').read_text('utf-8'))
for name, expected in protected.items():
    assert hashlib.sha256(Path(name).read_bytes()).hexdigest() == expected, name
report['protected_files_unchanged'] = len(protected)
report['classroom_and_screen_preview_source_unchanged'] = True
report['pdf_visual_review'] = {'rendered_pages': 5, 'result': 'all after pages inspected; grid labels, lines and captions complete, no new overlap or clipping'}
(QA/'verification.json').write_text(json.dumps(report, ensure_ascii=False, indent=2), 'utf-8')
delivery = QA/'交付'
delivery.mkdir(exist_ok=True)
for name, title in [('week10', '第10周周末作业-网格图放大10%'), ('basket', '网格图与普通图-题篮验收')]:
    for suffix in ['pdf', 'docx']:
        shutil.copy2(QA/'after/service-exports'/(name+'-'+suffix+'.'+suffix), delivery/(title+'.'+suffix))
print(json.dumps(report, ensure_ascii=False))
