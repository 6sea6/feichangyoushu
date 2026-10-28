"""Generate fixed legacy content-exchange vectors without importing backend/storage.

Only named AST definitions are executed. The SQLite store, assets and clock are
isolated in memory or a TemporaryDirectory; production data is never opened.
LaTeX conversion and image publication are deliberately outside these vectors.
"""
import argparse
import ast
import copy
import hashlib
import html
import json
import re
import sqlite3
import sys
import tempfile
import threading
import time
import types
import uuid
from dataclasses import dataclass, field
from html.parser import HTMLParser
from pathlib import Path

from bs4 import BeautifulSoup


ROOT = Path(__file__).resolve().parents[3]
STAMP = '2026-10-25T00:00:00+00:00'
SOURCES = ['backend/content_exchange.py', 'backend/main.py', 'backend/importer.py',
           'backend/formulas.py', 'backend/exports.py', 'backend/question_content.py']


def definitions(relative, names):
    tree = ast.parse((ROOT / relative).read_text(encoding='utf-8-sig'), filename=relative)
    selected = []
    for node in tree.body:
        if isinstance(node, (ast.FunctionDef, ast.ClassDef)) and node.name in names:
            selected.append(node)
        elif isinstance(node, ast.Assign) and any(isinstance(target, ast.Name) and target.id in names for target in node.targets):
            selected.append(node)
        elif (isinstance(node, ast.Expr) and isinstance(node.value, ast.Call)
              and isinstance(node.value.func, ast.Attribute) and isinstance(node.value.func.value, ast.Name)
              and node.value.func.value.id in names):
            selected.append(node)
    return compile(ast.fix_missing_locations(ast.Module(body=selected, type_ignores=[])), relative, 'exec')


class HTTPException(Exception):
    def __init__(self, status_code, detail):
        self.status_code, self.detail = status_code, detail


def unexpected(*_args, **_kwargs):
    raise AssertionError('Vector unexpectedly needs image or layout execution')


def reference_namespace(assets):
    package = types.ModuleType('_content_exchange_reference')
    package.__path__ = []
    sys.modules[package.__name__] = package
    namespace = dict(__name__=package.__name__, __package__=package.__name__,
                     copy=copy, hashlib=hashlib, html=html, json=json, re=re,
                     time=time, uuid=uuid, HTMLParser=HTMLParser, HTTPException=HTTPException,
                     dataclass=dataclass, field=field, BeautifulSoup=BeautifulSoup)
    exec(definitions('backend/exports.py', {'Node', 'TreeParser'}), namespace)
    exec(definitions('backend/importer.py', {'SAFE_TAGS', 'SAFE_ATTRS', 'VOID', 'Sanitizer', 'sanitize'}), namespace)
    namespace['save_image'] = unexpected
    exec(definitions('backend/formulas.py', {'FORMULA', 'render_formulas'}), namespace)
    exec(definitions('backend/question_content.py', {'search_text', 'validate_question_content'}), namespace)
    for suffix, values in {
        'exports': {'Node': namespace['Node'], 'TreeParser': namespace['TreeParser'], '_image_bytes': unexpected},
        'course_package': {'validate_print_layout': unexpected},
        'question_content': {name: namespace[name] for name in ('search_text', 'validate_question_content')},
    }.items():
        module = types.ModuleType(package.__name__ + '.' + suffix)
        module.__dict__.update(values)
        sys.modules[module.__name__] = module
    exec(definitions('backend/main.py', {'normalized_question'}), namespace)
    exec(definitions('backend/content_exchange.py', {
        'FORMAT', 'FIELDS', 'READ_ONLY', 'PREVIEWS', 'MAX_BYTES', 'error', 'digest',
        'unique_object', 'StrictHTML', 'template', 'preview', 'apply_preview',
    }), namespace)
    namespace['s'] = types.SimpleNamespace(ASSETS=assets, LOCK=threading.RLock(), now=lambda: STAMP)
    return namespace


def base_record():
    return dict(id=7, source_key='legacy:教学', revision=9, title='原题', stem_html='<p>原题 α + 1。</p>',
                pages=[dict(id='续页', html='<p>原题 α + 1。</p>', width=1.0, future=dict(flag=True))],
                knowledge=['旧知识'], methods=['旧方法'], difficulty=3, answer_html='<p>旧答案</p>',
                latex='', notes='', reviewed=False, answer_reviewed=True,
                future={'huge': 10**80+37, 'floats': [-0.0, 1e-7, 1e16], '$serde_json::private::Number': 'keep'})


def document(record, patch):
    return dict(format='math-bank-content', version=1, questions=[
        dict(id=record['id'], expected_revision=record['revision'], source_key=record['source_key'], **patch)])


def bind_store(namespace, records):
    connection = sqlite3.connect(':memory:')
    connection.row_factory = sqlite3.Row
    connection.execute('CREATE TABLE questions(id INTEGER PRIMARY KEY,payload TEXT)')
    for record in records:
        payload = copy.deepcopy(record)
        identity = payload.pop('id')
        connection.execute('INSERT INTO questions VALUES (?,?)', (identity, json.dumps(payload, ensure_ascii=False)))
    connection.commit()
    def get(_table, identity):
        row = connection.execute('SELECT payload FROM questions WHERE id=?', (identity,)).fetchone()
        return dict(json.loads(row['payload']), id=identity) if row else None
    namespace['s'].get = get
    namespace['s'].all_items = lambda _table: [get('questions', row['id']) for row in connection.execute('SELECT id FROM questions')]
    namespace['s'].connect = lambda: connection
    namespace['PREVIEWS'].clear()
    return connection


def generate():
    with tempfile.TemporaryDirectory(prefix='content-reference-') as temporary:
        namespace = reference_namespace(Path(temporary))
        original = base_record()
        digests = [original, {'题': ['√π', None, [], -0.0], 'a': 1},
                   {'revision': 10**70, 'raw': [1.0, 1e-5, 1e15, 1e16], 'value': 10**100+1}]
        output = dict(generator='AST-isolated legacy Python; no backend/storage import',
                      source_sha256={name: hashlib.sha256((ROOT / name).read_bytes()).hexdigest() for name in SOURCES},
                      record=original, digests=[dict(value=value, digest=namespace['digest'](value)) for value in digests])
        connection = bind_store(namespace, [original])
        output['template'] = namespace['template']('7')
        connection.close()
        cases = [
            ('metadata_and_trim', dict(title='新标题', knowledge=[' 代数 ', '代数', '通分'], methods=[], difficulty=5, notes='教师笔记'), []),
            ('control_space_tags', dict(knowledge=['\x1c代数\x1f']), []),
            ('changed_answer_unconfirmed', dict(answer_html='<p>新答案</p>'), []),
            ('changed_answer_confirmed', dict(answer_html='<p>新答案</p>'), [7]),
            ('unchanged_answer_keeps_review', dict(notes='备注'), []),
            ('explicit_clear_answer', dict(answer_html='', latex='', knowledge=[]), []),
        ]
        output['cases'] = []
        for name, patch, answers in cases:
            connection = bind_store(namespace, [original])
            raw = document(original, patch)
            visible = namespace['preview'](json.dumps(raw, ensure_ascii=False).encode(), namespace['normalized_question'])
            token = visible.pop('preview_id')
            result = namespace['apply_preview'](dict(preview_id=token, reviewed_ids=[7], answer_reviewed_ids=answers), namespace['normalized_question'])
            output['cases'].append(dict(name=name, document=raw, preview=visible, result=result,
                                        after=namespace['s'].get('questions', 7)))
            connection.close()
        invalid = [
            ('readonly_stem', dict(stem_html='<p>被改写</p>', notes='备注')),
            ('readonly_pages', dict(pages=[], notes='备注')),
            ('unknown_review', dict(reviewed=True, notes='备注')),
            ('duplicate_tags', dict(knowledge=['重复', '重复'])),
            ('boolean_difficulty', dict(difficulty=True)),
            ('empty_title', dict(title='\x1c\x1f')),
            ('script_answer', dict(answer_html='<script>not_executed()</script>')),
            ('event_answer', dict(answer_html='<p onclick="not_executed()">答案</p>')),
            ('external_answer', dict(answer_html='<img src="https://example.invalid/image.png">')),
            ('missing_asset', dict(answer_html='<img src="/assets/' + 'a'*64 + '.png">')),
        ]
        output['invalid'] = []
        for name, patch in invalid:
            connection = bind_store(namespace, [original])
            raw = document(original, patch)
            try:
                namespace['preview'](json.dumps(raw, ensure_ascii=False).encode(), namespace['normalized_question'])
                raise AssertionError('invalid vector unexpectedly accepted: ' + name)
            except HTTPException as error:
                output['invalid'].append(dict(name=name, document=raw, errors=error.detail['errors']))
            connection.close()
        return output


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    path = ROOT / 'crates/core/tests/fixtures/python-content-exchange.json'
    content = json.dumps(generate(), ensure_ascii=False, indent=2) + '\n'
    if args.check:
        if path.read_text(encoding='utf-8') != content:
            raise SystemExit('content-exchange vectors differ')
        print('content-exchange vectors match isolated legacy Python')
    else:
        path.write_text(content, encoding='utf-8')
        print(path)
