"""Shared logical catalog paths; package ownership and source PDFs stay intact."""
import copy
import hashlib
import json
import math
import re
from functools import lru_cache
from pathlib import Path

FIGURE_DEFAULTS = dict(figure_height=360, figure_center_x=1040, figure_top=350,
                      figure_right=1514, figure_max_width=1200, figure_text_gap=18)


def validate_catalog(catalog, sections):
    if not isinstance(catalog, dict) or not {'source','paths'} <= set(catalog) or set(catalog)-{'source','paths','section_sources'}:
        raise ValueError('逻辑目录须包含source和paths')
    source = catalog['source']
    if not isinstance(source, dict) or set(source) != {'id', 'title'} or not all(isinstance(v, str) and v.strip() for v in source.values()) or not re.fullmatch(r'[A-Za-z0-9_.:-]{1,160}', source['id']):
        raise ValueError('逻辑目录来源无效')
    paths = catalog['paths']
    if not isinstance(paths, dict) or set(paths) != set(sections):
        raise ValueError('逻辑目录必须完整对应全部栏目')
    overrides = catalog.get('section_sources', {})
    if not isinstance(overrides, dict) or not set(overrides) <= set(sections):
        raise ValueError('栏目来源必须引用本包已有栏目')
    source_titles = {source['id']: source['title']}
    for item in overrides.values():
        if not isinstance(item,dict) or set(item)!={'id','title'} or not all(isinstance(v,str) and v.strip() for v in item.values()) or not re.fullmatch(r'[A-Za-z0-9_.:-]{1,160}',item['id']):
            raise ValueError('栏目来源无效')
        if item['id'] in source_titles and source_titles[item['id']]!=item['title']:
            raise ValueError('相同来源ID的标题不一致')
        source_titles[item['id']]=item['title']
    titles = {}
    for path in paths.values():
        if not isinstance(path, list) or not 4 <= len(path) <= 10 or not all(isinstance(n, dict) for n in path):
            raise ValueError('逻辑目录层级无效')
        if [n.get('kind') for n in path[:3]] != ['course', 'chapter', 'lesson'] or path[-1].get('kind') != 'section':
            raise ValueError('逻辑目录须为资料类别、章、课时及栏目')
        seen = set(); prefix = ()
        for index, node in enumerate(path):
            if not isinstance(node, dict) or set(node) != {'id', 'title', 'kind'} or not isinstance(node['id'], str) or not re.fullmatch(r'[A-Za-z0-9_.:-]{1,160}', node['id']) or not isinstance(node['title'], str) or not node['title'].strip():
                raise ValueError('逻辑目录节点无效')
            if index >= 3 and node['kind'] not in ('topic', 'section'):
                raise ValueError('逻辑目录中间层仅支持专题和栏目')
            identity = (node['kind'], node['id'])
            if identity in seen: raise ValueError('逻辑目录节点循环')
            seen.add(identity); prefix += (identity,)
            if prefix in titles and titles[prefix] != node['title']: raise ValueError('相同逻辑目录ID的标题不一致')
            titles[prefix] = node['title']


def validate_classroom(value):
    limits = dict(figure_height=(140, 600), figure_center_x=(100, 1500), figure_top=(90, 700),
                  figure_right=(300, 1514), figure_max_width=(100, 1428), figure_text_gap=(0, 80))
    if not isinstance(value, dict) or set(value) != set(limits): raise ValueError('课堂题图默认参数不完整')
    for key, (low, high) in limits.items():
        number = value[key]
        if type(number) not in (int, float) or not math.isfinite(number) or not low <= number <= high:
            raise ValueError('课堂题图默认参数超出范围：' + key)


@lru_cache(maxsize=1)
def legacy_paths():
    document = json.loads(Path(__file__).with_name('legacy_catalog.json').read_text(encoding='utf-8'))
    result = {}
    for course in document['sources']:
        for chapter in course['chapters']:
            for lesson in chapter['lessons']:
                path = [{'id': n['id'], 'title': n['title'], 'kind': kind}
                        for n, kind in ((course, 'course'), (chapter, 'chapter'), (lesson, 'lesson'))]
                for key in lesson['source_keys']: result[key] = path
    return result


def navigation_path(question):
    if question.get('catalog_path'): return question['catalog_path']
    path = copy.deepcopy(legacy_paths().get(question.get('source_key'), []))
    if not path:
        return [{'id': question.get('source_'+key) or key+'-'+str(question.get(key)),
                 'title': question[key], 'kind': 'course' if key == 'group' else key}
                for key in ('group', 'chapter', 'lesson') if question.get(key)]
    title, separator, number = question.get('title', '').rpartition(' · ')
    if separator and re.match(r'^\d', number):
        section_id = path[-1]['id']+'-section-'+hashlib.sha256(title.encode()).hexdigest()[:12]
        path.append({'id': section_id, 'title': title, 'kind': 'section'})
    return path


def navigation_source(question):
    return question.get('catalog_source') or {
        'id': question.get('course_id') or (navigation_path(question) or [{'id': 'original'}])[0]['id'],
        'title': '原有练习' if question.get('source_key') in legacy_paths() else question.get('group', '原资料')}


def package_navigation(course, chapter, lesson, section):
    default = [{'id': n['id'], 'title': n['title'], 'kind': kind} for n, kind in
               ((course, 'course'), (chapter, 'chapter'), (lesson, 'lesson'), (section, 'section'))]
    catalog = course.get('catalog')
    return (copy.deepcopy(catalog['paths'][section['id']]) if catalog else default,
            copy.deepcopy(catalog.get('section_sources',{}).get(section['id'],catalog['source'])) if catalog else {'id': course['id'], 'title': course['title']})


def catalog_tree(questions, originals=None):
    """Read-only tree: lesson -> source -> original semantic subpath.

    Source nodes are a display projection, never written into catalog_path or
    used as extra classroom navigation pages. Identity includes the source so
    equal section IDs from separate materials cannot merge their questions.
    """
    roots = {}; seen = set()
    for q in questions:
        if q['id'] in seen: continue
        path = navigation_path(q)
        if not path: continue
        seen.add(q['id']); children = roots; prefix = ''; source = navigation_source(q)
        display_path = []
        for entry in path:
            display_path.append(entry)
            if entry['kind'] == 'lesson':
                display_path.append({**source, 'kind': 'source'})
        for entry in display_path:
            key = (entry['kind'], entry['id'])
            identity = ('course:'+entry['id']) if not prefix else prefix+':'+entry['kind']+':'+entry['id']
            node = children.setdefault(key, dict(id=identity, title=entry['title'], kind=entry['kind'],
                        question_ids=[], children={}, sources={}, originals=[]))
            node['question_ids'].append(q['id'])
            bucket=node['sources'].setdefault(source['id'], {**source, 'question_ids': [], 'originals': []})
            bucket['question_ids'].append(q['id'])
            if originals:
                for original in originals(q):
                    if original not in node['originals']: node['originals'].append(original)
                    if original not in bucket['originals']: bucket['originals'].append(original)
            prefix = identity; children = node['children']
        identity = 'question:'+str(q['id'])
        children[('question', str(q['id']))] = dict(id=identity, title=q['title'], kind='question',
                    question_id=q['id'], question_ids=[q['id']], children={}, sources={}, originals=[])
    def finish(nodes):
        return [{**n, 'children': finish(n['children']), 'sources': list(n['sources'].values())} for n in nodes.values()]
    return {'sources': finish(roots), 'uncatalogued_count': len(questions)-len(seen)}
