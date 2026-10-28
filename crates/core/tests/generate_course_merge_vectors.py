import argparse
import ast
import copy
import hashlib
import html
import json
import re
import sqlite3
import sys
import threading
import time
import types
from dataclasses import dataclass, field
from html.parser import HTMLParser
from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]
CREATED_AT = '2026-01-01T00:00:00+00:00'
UPDATED_AT = '2026-10-25T00:00:00+00:00'
SOURCE_FILES = [
    'backend/package_import.py',
    'backend/course_package.py',
    'backend/catalog_structure.py',
    'backend/question_content.py',
    'backend/exports.py',
]


def definitions(relative, names):
    source = (ROOT / relative).read_text(encoding='utf-8-sig')
    tree = ast.parse(source, filename=relative)
    found = []
    for node in tree.body:
        if isinstance(node, (ast.FunctionDef, ast.ClassDef)) and node.name in names:
            found.append(node)
        elif isinstance(node, ast.Assign) and any(
            isinstance(target, ast.Name) and target.id in names for target in node.targets
        ):
            found.append(node)
    module = ast.Module(body=found, type_ignores=[])
    return compile(ast.fix_missing_locations(module), relative, 'exec')


def reference_namespace():
    package = types.ModuleType('_course_merge_reference')
    package.__path__ = []
    sys.modules[package.__name__] = package
    namespace = {
        '__name__': package.__name__, '__package__': package.__name__,
        'copy': copy, 'html': html, 'json': json, 'hashlib': hashlib, 're': re,
        'time': time, 'dataclass': dataclass, 'field': field, 'HTMLParser': HTMLParser,
        'QUESTION_TYPES': ('选择题', '填空题', '解答题', '综合题', '待判断'),
    }
    exec(definitions('backend/exports.py', {'Node', 'TreeParser'}), namespace)
    exec(definitions('backend/course_package.py', {'canonical', 'sha', 'compatibility_pages'}), namespace)
    exec(definitions('backend/catalog_structure.py', {'package_navigation'}), namespace)
    exec(definitions('backend/question_content.py', {'content_from_pages', 'search_text'}), namespace)
    for module_name, names in [
        ('course_package', ['compatibility_pages']),
        ('catalog_structure', ['package_navigation']),
        ('question_content', ['content_from_pages']),
    ]:
        module = types.ModuleType(package.__name__ + '.' + module_name)
        for name in names:
            setattr(module, name, namespace[name])
        if module_name == 'question_content':
            module.validate_question_content = lambda question: None
        sys.modules[module.__name__] = module
    exec(definitions('backend/package_import.py', {'FIELDS', 'BODY', 'ANSWER', 'hashes', 'records', '_merge_catalog', 'apply'}), namespace)
    source = ast.parse((ROOT / 'backend/package_import.py').read_text(encoding='utf-8-sig'))
    preview = next(node for node in source.body if isinstance(node, ast.FunctionDef) and node.name == 'preview')
    loop = next(node for node in preview.body if isinstance(node, ast.For) and isinstance(node.target, ast.Name) and node.target.id == 'q')
    wrapper = ast.parse('def legacy_changes(incoming, old):\n changes=[]\n counts=dict(new=0,updated=0,unchanged=0,conflicts=0)\n baselines={}\n return changes\n')
    wrapper.body[0].body.insert(-1, loop)
    exec(compile(ast.fix_missing_locations(wrapper), 'backend/package_import.py:preview-loop', 'exec'), namespace)
    namespace['_preview_question'] = lambda question, binaries: copy.deepcopy(question)
    namespace['binaries'] = {}
    namespace['legacy_catalog'] = lambda: {'aliases': namespace.get('aliases', {})}
    namespace['PREVIEWS'] = {}
    namespace['HTTPException'] = RuntimeError
    return namespace


def evaluate(namespace, manifest, existing, incoming, selected):
    connection = sqlite3.connect(':memory:')
    connection.row_factory = sqlite3.Row
    connection.executescript('CREATE TABLE questions(id INTEGER PRIMARY KEY,source_key TEXT,payload TEXT); CREATE TABLE datasets(id TEXT PRIMARY KEY,payload TEXT);')
    if existing is not None:
        payload = copy.deepcopy(existing)
        identity = payload.pop('id')
        connection.execute('INSERT INTO questions VALUES (?,?,?)', (identity, payload['source_key'], json.dumps(payload, ensure_ascii=False)))
    connection.commit()
    namespace['s'] = types.SimpleNamespace(
        LOCK=threading.RLock(), connect=lambda: connection, now=lambda: UPDATED_AT,
    )
    namespace['aliases'] = {incoming['source_key']: existing['source_key']} if existing is not None else {}
    old = {existing['source_key']: existing} if existing is not None else {}
    changes = namespace['legacy_changes']([incoming], old)
    namespace['PREVIEWS']['case'] = {
        'expires': time.monotonic() + 60,
        'document': manifest, 'binaries': {}, 'incoming': [incoming], 'changes': changes,
        'dataset_baseline': namespace['sha'](namespace['canonical'](None)),
        'baselines': {existing['id']: namespace['sha'](namespace['canonical'](existing))} if existing else {},
        'digest': namespace['sha'](namespace['canonical'](manifest)),
    }
    namespace['apply']('case', [incoming['source_key']] if selected else [], backup=lambda: 'no-files-pure-reference')
    row = connection.execute('SELECT id,payload FROM questions').fetchone()
    result = json.loads(row['payload'])
    result['id'] = row['id']
    connection.close()
    return changes[0]['kind'], result


def generate():
    namespace = reference_namespace()
    fixture = json.loads((ROOT / 'crates/core/tests/fixtures/python-course-records.json').read_text(encoding='utf-8'))
    base_manifest = fixture['document']
    namespace['s'] = types.SimpleNamespace(now=lambda: CREATED_AT)
    base = namespace['records'](base_manifest)[0]
    base['id'] = 73
    base['notes'] = '个人笔记【题型：填空题】'
    base['unknown_personal'] = {'nested': ['保留', -0.0, None]}
    cases = []

    def run(name, local, manifest, selected=False):
        namespace['s'] = types.SimpleNamespace(now=lambda: CREATED_AT)
        incoming = namespace['records'](manifest)[0]
        kind, expected = evaluate(namespace, manifest, local, incoming, selected)
        cases.append(copy.deepcopy({'name': name, 'existing': local, 'incoming': incoming, 'kind': kind, 'use_incoming': selected, 'updated_at': UPDATED_AT, 'expected': expected}))
        return expected

    run('new', None, base_manifest)
    run('repeat', base, base_manifest)
    local = copy.deepcopy(base)
    local.update(stem_html='<p>本地正文</p>', plain_text='本地正文', body_edited=True)
    run('local-body-same-incoming', local, base_manifest)
    title = copy.deepcopy(base_manifest)
    title['course']['revision'] = 2
    title['questions'][0]['title'] = '标题独立更新'
    run('local-body-title-update', local, title)
    body = copy.deepcopy(title)
    body['questions'][0]['pages'][0]['html'] = '<p>新正文 α</p>'
    body['questions'][0]['answer_reviewed'] = True
    kept = run('body-keep', local, body)
    run('body-same-version-adopt', kept, body, True)
    reviewed = copy.deepcopy(base)
    reviewed['answer_reviewed'] = True
    answer = copy.deepcopy(title)
    answer['questions'][0]['answer_html'] = '<p>新答案</p>'
    answer['questions'][0]['answer_reviewed'] = True
    kept_answer = run('answer-keep', reviewed, answer)
    run('answer-same-version-adopt', kept_answer, answer, True)
    run('body-revokes-review', base, body)
    legacy = copy.deepcopy(base)
    del legacy['package_baseline']
    legacy['source_key'] = 'explicit:legacy-alias'
    kept_legacy = run('legacy-no-baseline-keep', legacy, body)
    run('legacy-no-baseline-adopt', kept_legacy, body, True)
    old_type = copy.deepcopy(base)
    del old_type['package_baseline']['question_type']
    old_type['question_type'] = '选择题'
    run('legacy-explicit-type', old_type, title)
    del old_type['question_type']
    run('legacy-absent-type', old_type, base_manifest)
    moved = copy.deepcopy(base_manifest)
    moved['course']['catalog'] = {
        'source': {'id': 'source:two', 'title': '补充练习'},
        'paths': {'section': [
            {'kind': 'course', 'id': 'c', 'title': '类别'},
            {'kind': 'chapter', 'id': 'ch', 'title': '章'},
            {'kind': 'lesson', 'id': 'le', 'title': '课时'},
            {'kind': 'section', 'id': 'se', 'title': '同名栏目'},
        ]},
    }
    run('catalog-only-update', base, moved)
    return {
        'format': 'math-bank-python-course-merge-vectors', 'version': 1,
        'generation': {
            'mode': 'AST-selected original functions, in-memory SQLite only; no backend imports or filesystem data writes',
            'excluded': 'ZIP, asset decoding, HTML safety validation, file publishing, preview cache lifetime',
            'source_sha256': {name: hashlib.sha256((ROOT / name).read_bytes()).hexdigest() for name in SOURCE_FILES},
        },
        'cases': cases,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    allowed_parent = ROOT / 'crates/core/tests/fixtures'
    if output.parent != allowed_parent or output.exists():
        raise SystemExit('output must be a new file inside crates/core/tests/fixtures')
    vectors = generate()
    output.write_text(json.dumps(vectors, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'cases': len(vectors['cases']), 'output': str(output), 'sha256': hashlib.sha256(output.read_bytes()).hexdigest()}))


if __name__ == '__main__':
    main()
