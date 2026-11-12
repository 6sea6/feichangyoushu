"""Read-only comparison of the independent or live metadata update."""
import hashlib
import json
import sqlite3
import sys
from pathlib import Path
from prepare import ROOT, WORKSPACE, OLD, table_manifest

formal = '--formal' in sys.argv
workspace = WORKSPACE if formal else ROOT / 'isolated-workspace'
before = sqlite3.connect((ROOT / 'before.sqlite3').as_uri() + '?mode=ro', uri=True)
after = sqlite3.connect((workspace / 'bank.sqlite3').as_uri() + '?mode=ro', uri=True)
old = {i: json.loads(p) for i, p in before.execute('select id,payload from questions')}
now = {i: json.loads(p) for i, p in after.execute('select id,payload from questions')}
plan = json.loads((ROOT / 'plan.json').read_text('utf8'))
expected = {i['before']['id']: i for i in plan['questions'] if i['before']['print_layout'] != i['print_layout']}
assert set(now) == set(old)
changed = {i for i in now if now[i] != old[i]}
assert changed == set(expected), changed
for i in changed:
    keys = {k for k in set(now[i]) | set(old[i]) if now[i].get(k) != old[i].get(k)}
    assert keys <= {'print_layout', 'revision', 'updated_at'}, (i, keys)
    assert now[i]['print_layout'] == expected[i]['print_layout']
    assert now[i]['revision'] == old[i].get('revision', 1) + 1
    for a, b in zip(old[i]['print_layout']['figures'], now[i]['print_layout']['figures']):
        assert {k:v for k,v in a.items() if k != 'complexity'} == {k:v for k,v in b.items() if k != 'complexity'}

manifest = json.loads((ROOT / 'before-manifest.json').read_text('utf8'))
tables = table_manifest(after)
different_tables = [name for name in tables if tables[name] != manifest['tables'].get(name)]
assert set(different_tables) <= {'questions', 'workspace_meta', 'question_index', 'question_catalog'}, different_tables
assets = {str(p.relative_to(workspace / 'assets')): hashlib.sha256(p.read_bytes()).hexdigest() for p in (workspace / 'assets').rglob('*') if p.is_file()}
assert all(manifest['assets'].get(name) == digest for name, digest in assets.items())
if formal:
    assert assets == manifest['assets']
else:
    for item in plan['questions']:
        for page in item['before']['course_layout']:
            for figure in page.get('figures', []):
                assert figure['src'].removeprefix('/assets/') in assets

prefix = 'final' if formal else 'isolated-applied'
html = ROOT / (prefix + '.html')
assert html.read_bytes() == (ROOT / 'preview.html').read_bytes() == (OLD / '历史题图更新-课堂HTML.html').read_bytes()
report = json.loads((ROOT / (prefix + '.json')).read_text('utf8'))
for q in report['questions']:
    assert {k:v for k,v in q.items() if k != 'id'} == now[q['id']]
summary = json.loads((ROOT / 'summary.json').read_text('utf8'))
result = dict(summary, total_questions=len(now), unchanged_questions=len(now)-len(changed), source_body_review_layout_unchanged=True, assets_unchanged=len(assets), different_tables=different_tables, all_other_tables_unchanged=True, html_identical_to_previously_verified_44_pages=True, html_sha256=hashlib.sha256(html.read_bytes()).hexdigest(), workspace=str(workspace), formal=formal)
(ROOT / ('formal-verification.json' if formal else 'isolated-verification.json')).write_text(json.dumps(result, ensure_ascii=False, indent=2), 'utf8')
print(json.dumps(result, ensure_ascii=True))
