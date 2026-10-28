import argparse
import ast
import copy
import hashlib
import json
import re
import unicodedata
from functools import lru_cache
from pathlib import Path

from generate_course_merge_vectors import ROOT, definitions


def reference_namespace():
    namespace = {
        '__file__': str(ROOT / 'backend/catalog_structure.py'),
        'copy': copy, 'hashlib': hashlib, 'json': json, 're': re,
        'lru_cache': lru_cache, 'Path': Path,
    }
    exec(definitions('backend/catalog_structure.py', {'legacy_paths', 'navigation_path', 'navigation_source', 'catalog_tree'}), namespace)
    exec(definitions('backend/import_structure.py', {'preview_structure'}), namespace)
    tree = ast.parse((ROOT / 'backend/package_import.py').read_text(encoding='utf-8-sig'))
    catalog = next(node for node in tree.body if isinstance(node, ast.FunctionDef) and node.name == 'catalog')
    wrapper = ast.parse('def ordered_reference(questions, datasets):\n return ordered\n')
    selected = []
    started = False
    for node in catalog.body:
        if isinstance(node, ast.Assign) and any(isinstance(target, ast.Name) and target.id == 'by_source' for target in node.targets):
            started = True
        if not started:
            continue
        if isinstance(node, ast.Assign) and any(isinstance(target, ast.Name) and target.id == 'courses' for target in node.targets):
            break
        selected.append(node)
    wrapper.body[0].body = selected + wrapper.body[0].body
    exec(compile(ast.fix_missing_locations(wrapper), 'backend/package_import.py:catalog-ordering', 'exec'), namespace)
    legacy = json.loads((ROOT / 'backend/legacy_catalog.json').read_text(encoding='utf-8-sig'))
    namespace['legacy_catalog'] = lambda: legacy
    return namespace, legacy


def path(lesson='lesson', title='课时'):
    return [
        {'id': 'group', 'title': '课时练习', 'kind': 'course'},
        {'id': 'chapter', 'title': '章', 'kind': 'chapter'},
        {'id': lesson, 'title': title, 'kind': 'lesson'},
        {'id': 'section', 'title': '栏目', 'kind': 'section'},
    ]


def question(identity, route=None, source='original'):
    return {
        'id': identity, 'title': '题目', 'catalog_path': route or path(),
        'catalog_source': {'id': source, 'title': '原有练习' if source == 'original' else '补充练习'},
    }


def generate():
    if unicodedata.unidata_version != '15.0.0':
        raise ValueError('reference must use the baseline Python Unicode 15.0.0')
    namespace, legacy = reference_namespace()
    previews = []

    def preview(name, old, changes):
        previews.append(copy.deepcopy({
            'name': name, 'existing': old, 'changes': changes,
            'expected': namespace['preview_structure'](old, changes),
        }))

    preview('new-reuses-ancestors-shows-unchanged-source', [question(1), question(2)], [{'key': 'new', 'kind': 'new', 'incoming': question(None, source='supplement')}])
    preview('conflict-still-moves-metadata', [question(1)], [{'id': 1, 'key': 'q', 'kind': 'conflict', 'incoming': question(None, path('moved', '新课时'))}])
    preview('repeat', [question(1)], [{'id': 1, 'key': 'q', 'kind': 'unchanged', 'incoming': question(None)}])
    preview('rename-identity-stays', [question(1)], [{'id': 1, 'key': 'q', 'kind': 'updated', 'incoming': question(None, path(title='课时新名称'))}])
    preview('same-title-different-identity', [question(1)], [{'key': 'new', 'kind': 'new', 'incoming': question(None, path('another'))}])
    preview('unmentioned-stays-in-old-branch', [question(1), question(2)], [{'id': 1, 'key': 'q', 'kind': 'updated', 'incoming': question(None, path('moved', '新课时'))}])
    preview('source-transfer-with-unchanged-path', [question(1), question(2)], [{'id': 1, 'key': 'q', 'kind': 'updated', 'incoming': question(None, source='supplement')}])
    preview('two-moves-aggregate', [question(1), question(2)], [
        {'id': identity, 'key': str(identity), 'kind': 'updated', 'incoming': question(None, path('moved', '新课时'))}
        for identity in (1, 2)
    ])

    trees = []
    for prefix in ('', 'renamed-'):
        route = [dict(kind=kind, id=prefix + kind, title=title) for kind, title in [
            ('course', '课程'), ('chapter', '章'), ('lesson', '课时'), ('topic', '专题'), ('section', '同名栏目')
        ]]
        questions = [dict(id=identity, title=str(identity), catalog_path=copy.deepcopy(route), catalog_source=dict(id=prefix + source, title=title))
                     for identity, source, title in [(1, 'a', '资料甲'), (2, 'a', '资料甲'), (3, 'b', '资料乙')]]
        originals = {str(identity): [{'id': 'pdf' + source}] for identity, source in [(1, prefix + 'a'), (2, prefix + 'a'), (3, prefix + 'b')]}
        for count in (2, 3):
            selected = questions[:count]
            trees.append({'name': prefix + 'source-count-' + str(count - 1), 'questions': selected, 'originals': originals,
                          'expected': namespace['catalog_tree'](selected, lambda item: originals[str(item['id'])])})
    trees.append({'name': 'duplicate-and-uncatalogued-count', 'questions': [question(1), question(1), {'id': 5, 'title': '无归属'}], 'originals': {},
                  'expected': namespace['catalog_tree']([question(1), question(1), {'id': 5, 'title': '无归属'}])})

    source_key = legacy['sources'][0]['chapters'][0]['lessons'][0]['source_keys'][0]
    navigation = []
    for name, item in [
        ('legacy-ascii-number', {'source_key': source_key, 'title': '原栏目 · 11'}),
        ('legacy-arabic-number', {'source_key': source_key, 'title': '栏目 · ١'}),
        ('legacy-last-separator', {'source_key': source_key, 'title': '栏目 · 中间 · 2'}),
        ('legacy-no-number', {'source_key': source_key, 'title': '栏目 · 二'}),
        ('legacy-post-unicode15-number', {'source_key': source_key, 'title': '栏目 · \U0001ccf0'}),
        ('explicit-path-priority', question(7)),
        ('fallback-directory-source-identities', {'id': 8, 'title': '题', 'group': '类别', 'chapter': '章', 'lesson': '课时', 'source_chapter': 'original-chapter'}),
        ('empty-fallback', {'id': 9, 'title': '无归属'}),
    ]:
        navigation.append({'name': name, 'question': item, 'path': namespace['navigation_path'](item), 'source': namespace['navigation_source'](item)})

    ordering_questions = [
        dict(question(1), source_key='course:older:q1'),
        dict(question(2), source_key=source_key, package_source_key='course:latest:moved'),
        dict(question(3), source_key='course:latest:q3'),
        dict(question(4), source_key='uncatalogued'),
        dict(question(5), source_key='course:older:q5'),
    ]
    datasets = [
        {'id': course_id, 'chapters': [{'lessons': [{'sections': [{'question_ids': ids}]}]}]}
        for course_id, ids in [('older', ['q5', 'q1']), ('latest', ['q3', 'moved'])]
    ]
    return {
        'format': 'math-bank-python-course-catalog-vectors', 'version': 1,
        'generation': {'mode': 'AST-selected original pure functions; no backend imports, database access or data writes',
                       'unicode_version': unicodedata.unidata_version,
                       'source_sha256': {name: hashlib.sha256((ROOT / name).read_bytes()).hexdigest() for name in [
                           'backend/catalog_structure.py', 'backend/import_structure.py', 'backend/package_import.py', 'backend/legacy_catalog.json']}},
        'navigation': navigation, 'trees': trees, 'previews': previews,
        'ordering': [{'questions': ordering_questions, 'datasets': datasets,
                      'expected': namespace['ordered_reference'](ordering_questions, datasets)}],
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    if output.parent != ROOT / 'crates/core/tests/fixtures' or output.exists():
        raise SystemExit('output must be a new file inside crates/core/tests/fixtures')
    vectors = generate()
    output.write_text(json.dumps(vectors, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'output': str(output), 'sha256': hashlib.sha256(output.read_bytes()).hexdigest(),
                      'navigation': len(vectors['navigation']), 'trees': len(vectors['trees']), 'previews': len(vectors['previews'])}))


if __name__ == '__main__':
    main()
