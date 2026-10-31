from pathlib import Path
import sqlite3, json, hashlib, shutil, re

QA = Path(__file__).resolve().parent
ROOT = QA.parents[1]
LIVE = ROOT / 'dev-runtime/test-data/workspace'
with sqlite3.connect((LIVE / 'bank.sqlite3').as_uri() + '?mode=ro', uri=True) as src, sqlite3.connect(QA / 'baseline.sqlite3') as dst:
    src.backup(dst)
with sqlite3.connect(QA / 'baseline.sqlite3') as db:
    rows = [dict(json.loads(raw), id=i) for i, raw in db.execute("select id,payload from questions where source_key like 'course:g7-tests-20261030:test7-q%'")]
rows.sort(key=lambda q: int(q['number']))
assert len(rows) == 25
target = next(q for q in rows if q['number'] == '12')
ordinary = next(q for q in rows if q['number'] == '9')
assert target['print_layout']['figures'][0]['role'] == 'grid'
assert ordinary['print_layout']['figures'][0]['role'] == 'diagram'
ids = [q['id'] for q in rows]
sources = set(re.findall(r'/assets/[0-9a-f]{64}\.[a-zA-Z0-9]+', json.dumps(rows, ensure_ascii=False)))
protected = {p: hashlib.sha256(Path(p).read_bytes()).hexdigest() for p in json.loads((ROOT / 'qa/flowchart-limit-20261031/protected.json').read_text('utf-8'))}
for p in [ROOT/'frontend/src/continuousPreview.ts', *sorted((ROOT/'crates/render/resources/classroom').rglob('*'))]:
    if p.is_file():
        protected[str(p)] = hashlib.sha256(p.read_bytes()).hexdigest()
(QA / 'protected.json').write_text(json.dumps(protected, ensure_ascii=False, indent=2), 'utf-8')
shutil.copy2(ROOT/'crates/core/src/print_rules/figure_size.rs', QA/'figure-size-before.rs')
shutil.copy2(ROOT/'crates/core/src/print_rules/fixtures/legacy_rules.json', QA/'rules-before.json')
for phase in ['before', 'after']:
    root = QA / phase
    workspace = root / 'workspace'
    workspace.mkdir(parents=True)
    (workspace / 'assets').mkdir()
    shutil.copy2(QA/'baseline.sqlite3', workspace/'bank.sqlite3')
    for source in sources:
        path = LIVE / source.lstrip('/')
        assert path.is_file(), path
        shutil.copy2(path, workspace/source.lstrip('/'))
    with sqlite3.connect(workspace/'bank.sqlite3') as db:
        bid = db.execute('select coalesce(max(id),0)+1 from baskets').fetchone()[0]
        pair = [target['id'], ordinary['id']]
        basket = {'id': bid, 'name': '网格图默认放大10%验收', 'question_ids': pair,
                  'items': [{'question_id': i, 'score': None, 'answer_space': 3} for i in pair],
                  'settings': {'space_mode': 'auto', 'answer_space': 3}}
        db.execute('insert into baskets(id,payload) values(?,?)', (bid, json.dumps(basket, ensure_ascii=False)))
    cases = []
    for name, title, source in [('week10', '第10周周末作业', {'kind': 'catalog', 'question_ids': ids}),
                                ('basket', basket['name'], {'kind': 'basket', 'basket_id': bid, 'draft': None})]:
        for fmt in ['pdf', 'docx']:
            cases.append({'name': name+'-'+fmt, 'workspace': str(workspace), 'request': {
                'source': source, 'format': fmt, 'teacher': False, 'title': title}})
    (root/'requests.json').write_text(json.dumps(cases, ensure_ascii=False, indent=2), 'utf-8')
(QA/'selection.json').write_text(json.dumps({'catalog_question_ids': ids, 'basket_question_ids': pair,
                                           'target_id': target['id'], 'ordinary_id': ordinary['id'],
                                           'asset_count': len(sources)}, ensure_ascii=False, indent=2), 'utf-8')
print(json.dumps({'week10_questions':len(rows),'assets':len(sources),'protected_files':len(protected)}))
