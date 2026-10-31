from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
from PIL import Image
import sqlite3, json, hashlib, logging, shutil
import pdfplumber

logging.getLogger().setLevel(logging.ERROR)
QA = Path(__file__).resolve().parent
ROOT = QA.parents[1]
TARGETS = [1334, 1477]

def db(path):
    return sqlite3.connect(path.as_uri() + '?mode=ro', uri=True)

def check_database(path, live=False):
    with db(QA / 'baseline.sqlite3') as before, db(path) as after:
        a = dict(before.execute('select id,payload from questions'))
        b = dict(after.execute('select id,payload from questions'))
        assert len(a) == len(b) == 1487
        assert sorted(i for i in a if a[i] != b[i]) == TARGETS
        details = []
        for i in TARGETS:
            old, new = json.loads(a[i]), json.loads(b[i])
            changed = {k for k in old.keys() | new.keys() if old.get(k) != new.get(k)}
            assert changed == {'print_layout', 'revision', 'updated_at'}, changed
            assert new['revision'] == old['revision'] + 1
            expected = json.loads(json.dumps(old['print_layout']))
            assert expected['figures'][0]['role'] == 'diagram'
            expected['figures'][0]['role'] = 'flowchart'
            assert new['print_layout'] == expected
            assert 'width_mm' not in new['print_layout']['figures'][0]
            details.append({'id': i, 'changed_fields': sorted(changed),
                            'revision_before': old['revision'], 'revision_after': new['revision']})
        tables = [r[0] for r in before.execute("select name from sqlite_master where type='table'")]
        for t in tables:
            if t in ['questions', 'workspace_meta']:
                continue
            ar = before.execute('select * from ' + t + ' order by 1').fetchall()
            br = after.execute('select * from ' + t + ' order by 1').fetchall()
            if t == 'baskets' and not live:
                assert br[:len(ar)] == ar and len(br) == len(ar) + 1
            else:
                assert ar == br, t
        return {'updated': 2, 'unchanged_questions': 1485, 'records': details,
                'body_answers_review_classroom_personal_and_projections_preserved': True}

sources = {}
with db(QA / 'baseline.sqlite3') as base:
    for i, width in [(1477, 68), (1334, 80)]:
        q = json.loads(base.execute('select payload from questions where id=?', (i,)).fetchone()[0])
        source = ROOT / 'dev-runtime/test-data/workspace' / q['course_layout'][0]['figures'][0]['src'].lstrip('/')
        with Image.open(source) as im:
            w, h = im.size
        sources[i] = {'width_mm': width, 'height_mm': width * h / w, 'bytes': source.read_bytes()}

report = {'copy': check_database(QA / 'workspace/bank.sqlite3'), 'pdf': {}, 'word': {},
          'word_visual_rendering': 'not performed; no desktop or WPS control'}
ns = {'wp': 'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'}
for name, ids in [('week10', [1477]), ('week14', [1334]), ('basket', [1477, 1334])]:
    with pdfplumber.open(QA / 'service-exports' / (name + '-pdf.pdf')) as d:
        assert len(d.pages) == 1
        page = d.pages[0]
        assert len(page.images) == len(ids)
        geometry = []
        for im, i in zip(page.images, ids):
            width = (im['x1'] - im['x0']) * 25.4 / 72
            height = (im['bottom'] - im['top']) * 25.4 / 72
            assert abs(width - sources[i]['width_mm']) < .3
            assert abs(height - sources[i]['height_mm']) < .2
            assert 0 <= im['x0'] < im['x1'] <= page.width
            assert 0 <= im['top'] < im['bottom'] <= page.height
            assert not any(c['x0'] < im['x1'] - .8 and c['x1'] > im['x0'] + .8
                           and c['top'] < im['bottom'] - .8 and c['bottom'] > im['top'] + .8
                           for c in page.chars), 'page text overlaps figure'
            geometry.append({'question_id': i, 'width_mm': round(width, 4), 'height_mm': round(height, 4)})
        report['pdf'][name] = {'pages': 1, 'pictures': geometry, 'page_text_overlap': False}
    with ZipFile(QA / 'service-exports' / (name + '-docx.docx')) as z:
        root = E.fromstring(z.read('word/document.xml'))
        extents = root.findall('.//wp:extent', ns)
        assert len(extents) == len(ids)
        for extent, i in zip(extents, ids):
            assert abs(int(extent.get('cx')) / 36000 - sources[i]['width_mm']) < .0001
            assert abs(int(extent.get('cy')) / 36000 - sources[i]['height_mm']) < .001
        media = [z.read(n) for n in z.namelist() if n.startswith('word/media/')]
        assert sorted(media) == sorted(sources[i]['bytes'] for i in ids)
        report['word'][name] = {'picture_count': len(ids), 'width_mm': [sources[i]['width_mm'] for i in ids],
                                'original_media_bytes_unchanged': True, 'geometry_verified': True}

with db(QA / 'baseline.sqlite3') as base, db(QA / 'conflict-workspace/bank.sqlite3') as conflict:
    assert dict(base.execute('select id,payload from questions')) == dict(conflict.execute('select id,payload from questions'))
assert not (QA / 'conflict-must-not-exist.sqlite3').exists()
assert not (QA / 'conflict-must-not-exist.json').exists()
report['second_patch_conflict_stopped_entire_batch_before_backup'] = True
protected = json.loads((QA / 'protected.json').read_text('utf-8'))
for p, sha in protected.items():
    assert hashlib.sha256(Path(p).read_bytes()).hexdigest() == sha, p
report['protected_files_unchanged'] = len(protected)
report['copy_idempotence'] = json.loads((QA / 'copy-repeat.json').read_text())
assert report['copy_idempotence'] == {'updated': 0, 'already_applied': 2}
if (QA / 'live-update.json').exists():
    report['live'] = check_database(ROOT / 'dev-runtime/test-data/workspace/bank.sqlite3', True)
    report['live_idempotence'] = json.loads((QA / 'live-repeat.json').read_text())
    assert report['live_idempotence'] == {'updated': 0, 'already_applied': 2}
(QA / 'verification.json').write_text(json.dumps(report, ensure_ascii=False, indent=2), 'utf-8')
out = QA / '交付'
out.mkdir(exist_ok=True)
for name, label in [('week10', '第10周流程图-目录'), ('week14', '第14周流程图-目录'), ('basket', '流程图两倍上限-题篮')]:
    for suffix in ['pdf', 'docx']:
        shutil.copy2(QA / 'service-exports' / (name + '-' + suffix + '.' + suffix), out / (label + '.' + suffix))
print(json.dumps(report, ensure_ascii=False))
