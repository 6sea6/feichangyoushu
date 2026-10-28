"""Local course-package previews, conservative updates, and source-order catalog."""
import base64
import copy
import json
import re
import time
import uuid
from functools import lru_cache
from pathlib import Path

from fastapi import HTTPException
from . import storage as s
from .course_package import canonical, sha, read_package, compatibility_pages
from .question_types import QUESTION_TYPES
from .originals import store_original, catalog_originals

PREVIEWS = {}
FIELDS = ('title', 'number', 'question_type', 'stem_html', 'pages', 'course_layout', 'print_layout', 'answer_html', 'answer_reviewed', 'knowledge', 'methods', 'difficulty', 'classroom_layout')
BODY = ('stem_html', 'pages', 'course_layout', 'print_layout')
ANSWER = ('answer_html', 'answer_reviewed')


@lru_cache(maxsize=1)
def legacy_catalog():
    return json.loads(Path(__file__).with_name('legacy_catalog.json').read_text(encoding='utf-8'))


def hashes(question):
    return {key: sha(canonical(question.get(key))) for key in FIELDS}


def records(document):
    course = document['course']; questions = {q['id']: q for q in document['questions']}; result = []
    for chapter in document['chapters']:
        for lesson in chapter['lessons']:
            for section in lesson['sections']:
                from .catalog_structure import package_navigation
                path, navigation_source = package_navigation(course, chapter, lesson, section)
                for qid in section['question_ids']:
                    source = questions[qid]; pages = compatibility_pages(source['pages'])
                    stem = ''.join('<div class="source-page">' + page['html'] + '</div>' for page in pages)
                    q = {'source_key': 'course:' + course['id'] + ':' + qid, 'source_question_id': qid,
                         'course_id': course['id'], 'catalog_path': path, 'title': source['title'], 'number': source.get('number', ''),
                         'question_type': source.get('question_type',section['title'] if section['title'] in QUESTION_TYPES else '待判断'),
                         'group': course['title'], 'chapter': chapter['title'], 'lesson': lesson['title'], 'section': section['title'],
                         'source_chapter': chapter['id'], 'source_lesson': lesson['id'], 'source_section': section['id'],
                         'course_layout': source['pages'], 'print_layout': copy.deepcopy(source.get('print_layout')), 'pages': pages, 'source_pages': copy.deepcopy(pages),
                         'stem_html': stem, 'plain_text': re.sub('<[^>]+>', ' ', stem), 'revision': 1, 'created_at': s.now(),
                         'answer_html': source.get('answer_html', ''), 'answer_reviewed': bool(source.get('answer_reviewed', False)),
                         'knowledge': source.get('knowledge', []), 'methods': source.get('methods', []), 'difficulty': source.get('difficulty', 3),
                         'notes': '', 'reviewed': False, 'body_edited': False, 'transcription_status': 'original_text',
                         'source_sha256': sha(canonical(source)), 'source_file': course['title']}
                    q['catalog_source'] = navigation_source
                    q['classroom_layout'] = copy.deepcopy(course.get('classroom'))
                    for field, kind in (('group','course'), ('chapter','chapter'), ('lesson','lesson')):
                        q[field] = next(n['title'] for n in path if n['kind'] == kind)
                    from .question_content import validate_question_content,content_from_pages
                    q.update(content_from_pages(source))
                    validate_question_content(q)
                    q['package_incoming_hash'] = sha(canonical(source))
                    q['package_baseline'] = hashes(q)
                    result.append(q)
    return result


def _preview_question(question, binaries):
    q = copy.deepcopy(question)
    for name, raw in binaries.items():
        if not name.startswith('assets/'): continue
        reference = '/' + name
        if reference not in q['stem_html'] and not any(reference in page['html'] for page in q['pages']):
            continue
        ext = name.rsplit('.', 1)[-1]; mime = 'image/svg+xml' if ext == 'svg' else 'image/' + ('jpeg' if ext == 'jpg' else ext)
        uri = 'data:' + mime + ';base64,' + base64.b64encode(raw).decode()
        q['stem_html'] = q['stem_html'].replace('/' + name, uri)
        for page in q['pages']: page['html'] = page['html'].replace('/' + name, uri)
        for page in q.get('course_layout',[]):
            for figure in page.get('figures',[]):
                if figure['src']==reference:figure['src']=uri
    return q


def preview(raw):
    try: document, binaries = read_package(raw)
    except Exception as error:
        # ZIP/JSON/image parsing failures all leave local data untouched.
        raise HTTPException(422, '数据包校验失败：' + str(error)) from error
    course = document['course']; incoming = records(document)
    with s.connect() as connection:
        row = connection.execute('SELECT payload FROM datasets WHERE id=?', (course['id'],)).fetchone()
        dataset = json.loads(row['payload']) if row else None
        old = {row['source_key']: dict(json.loads(row['payload']), id=row['id']) for row in connection.execute('SELECT id,source_key,payload FROM questions')}
    digest = sha(canonical(document))
    if dataset and (course['revision'] < dataset['revision'] or (course['revision'] == dataset['revision'] and digest != dataset['digest'])):
        raise HTTPException(409, '课程版本较旧或同版本内容不同，请由制作者提高版本后重试')
    changes, counts = [], {'new': 0, 'updated': 0, 'unchanged': 0, 'conflicts': 0}
    baselines = {}
    for q in incoming:
        existing = old.get(q['source_key']) or old.get(legacy_catalog()['aliases'].get(q['source_key'])); fields = []
        if not existing: kind = 'new'
        else:
            baselines[existing['id']] = sha(canonical(existing))
            fields = [key for key in FIELDS if q.get(key) != existing.get(key)]
            previous = existing.get('package_baseline', {})
            local = hashes(existing); fresh = hashes(q)
            overlaps = [key for key in FIELDS if key in previous and local[key] != previous[key] and fresh[key] != previous[key] and local[key] != fresh[key]]
            body_changed = any(fresh[key] != previous.get(key, local[key]) for key in BODY)
            local_body_changed = any(local[key] != previous.get(key, local[key]) for key in BODY)
            answer_changed = any(fresh[key] != previous.get(key, local[key]) for key in ANSWER)
            local_answer_changed = any(local[key] != previous.get(key, local[key]) for key in ANSWER)
            pending = existing.get('package_pending', {})
            pending_diff = any(existing.get(key) != q.get(key) for key in pending.get('fields', []))
            if not previous and fields:kind = 'conflict'
            elif pending_diff:kind = 'conflict'
            elif q['package_incoming_hash'] == existing.get('package_incoming_hash'):
                missing_type = ('question_type' not in previous and not existing.get('question_type')
                                and q['question_type'] != '待判断')
                kind = 'updated' if any(q.get(key) != existing.get(key) for key in ('catalog_path','catalog_source','classroom_layout')) or missing_type else 'unchanged'
            elif overlaps or (answer_changed and local_answer_changed) or (body_changed and (local_body_changed or existing.get('body_edited') or existing.get('reviewed'))): kind = 'conflict'
            else: kind = 'updated'
        counts['conflicts' if kind == 'conflict' else kind] += 1
        change = {'key': q['source_key'], 'id': existing['id'] if existing else None, 'title': q['title'], 'kind': kind, 'fields': fields,
                  'incoming': _preview_question(q, binaries), 'path': [n['title'] for n in q['catalog_path']]}
        if existing: change['local'] = existing
        changes.append(change)
    token = uuid.uuid4().hex
    for key, value in list(PREVIEWS.items()):
        if value['expires'] < time.monotonic(): PREVIEWS.pop(key, None)
    PREVIEWS[token] = {'document': document, 'binaries': binaries, 'incoming': incoming, 'changes': changes,
                       'baselines': baselines, 'dataset_baseline': sha(canonical(dataset)), 'digest': digest, 'expires': time.monotonic() + 1800}
    from .import_structure import preview_structure
    structure = preview_structure(list(old.values()), changes)
    return {'preview_id': token, 'package': course, 'counts': counts, 'changes': changes, 'sources': [], 'structure': structure,
            'originals': [{**item, 'sha256': item['file'].split('/')[-1][:-4], 'size': len(binaries[item['file']])} for item in document['originals']]}


def _merge_catalog(new, old):
    """Missing questions remain available; moving a stable ID does not duplicate it."""
    result = copy.deepcopy(new)
    present = {qid for ch in new for le in ch['lessons'] for se in le['sections'] for qid in se['question_ids']}
    for old_ch in old:
        for old_le in old_ch['lessons']:
            for old_se in old_le['sections']:
                missing = [qid for qid in old_se['question_ids'] if qid not in present]
                if not missing: continue
                ch = next((c for c in result if c['id'] == old_ch['id']), None)
                if ch is None: ch = {'id': old_ch['id'], 'title': old_ch['title'], 'lessons': []}; result.append(ch)
                le = next((l for l in ch['lessons'] if l['id'] == old_le['id']), None)
                if le is None: le = {'id': old_le['id'], 'title': old_le['title'], 'sections': []}; ch['lessons'].append(le)
                se = next((v for v in le['sections'] if v['id'] == old_se['id']), None)
                if se is None: se = {'id': old_se['id'], 'title': old_se['title'], 'question_ids': []}; le['sections'].append(se)
                se['question_ids'].extend(missing)
    return result


def apply(token, use_incoming=(), backup=None):
    cached = PREVIEWS.get(token)
    if not cached or cached['expires'] < time.monotonic(): raise HTTPException(409, '预览已过期，请重新选择数据包')
    allowed = {change['key'] for change in cached['changes'] if change['kind'] == 'conflict'}
    if not set(use_incoming) <= allowed: raise HTTPException(422, '新版选择包含非冲突题目')
    if backup is None:
        from .main import backup_archive
        backup = backup_archive
    document = cached['document']; course = document['course']; result = {'ok': True, 'new': 0, 'updated': 0, 'kept_local': 0, 'question_ids': []}
    with s.LOCK, s.connect() as connection:
        connection.execute('BEGIN IMMEDIATE')
        row = connection.execute('SELECT payload FROM datasets WHERE id=?', (course['id'],)).fetchone()
        old_dataset = json.loads(row['payload']) if row else None
        if sha(canonical(old_dataset)) != cached['dataset_baseline']: raise HTTPException(409, '课程已变化，请重新预览')
        for identity, fingerprint in cached['baselines'].items():
            row = connection.execute('SELECT payload FROM questions WHERE id=?', (identity,)).fetchone()
            if not row or sha(canonical(dict(json.loads(row['payload']), id=identity))) != fingerprint: raise HTTPException(409, '预览后题目已变化，请重新预览')
        # Backup reads the committed DB through SQLite's backup API.
        result['previous_backup'] = backup()
        for name, raw in cached['binaries'].items():
            if not name.startswith('assets/'): continue
            target = s.ASSETS / name.split('/')[-1]
            if target.exists() and sha(target.read_bytes()) != target.stem: raise HTTPException(422, '本地已有素材损坏：' + target.name)
            if not target.exists(): target.write_bytes(raw)
        for incoming, change in zip(cached['incoming'], cached['changes']):
            existing = change.get('local'); kind = change['kind']
            if not existing:
                cursor = connection.execute('INSERT INTO questions(source_key,payload) VALUES (?,?)', (incoming['source_key'], json.dumps(incoming, ensure_ascii=False)))
                identity = cursor.lastrowid; result['new'] += 1
            else:
                identity = existing['id']; q = copy.deepcopy(existing); q.pop('id', None)
                keep = kind == 'conflict' and incoming['source_key'] not in use_incoming
                # Catalog metadata can move while every local learning record
                # remains attached to the same integer question ID.
                for key in ('catalog_path', 'catalog_source', 'course_id', 'group', 'chapter', 'lesson', 'section', 'source_chapter', 'source_lesson', 'source_section'):
                    q[key] = incoming[key]
                q['package_source_key'] = incoming['source_key']
                if kind != 'unchanged':
                    prior = existing.get('package_baseline', {}); current_hashes = hashes(existing); fresh_hashes = hashes(incoming)
                    if keep: result['kept_local'] += 1
                    else: result['updated'] += 1
                    # Body is one atomic group: a locally edited stem must not
                    # be paired with stale source pages or classroom figures.
                    upstream_body = any(fresh_hashes[key] != prior.get(key, current_hashes[key]) for key in BODY)
                    local_body = any(current_hashes[key] != prior.get(key, current_hashes[key]) for key in BODY)
                    selected = incoming['source_key'] in use_incoming
                    pending_fields = existing.get('package_pending',{}).get('fields',[])
                    replace_body = (upstream_body or selected and any(key in pending_fields for key in BODY)) and (not keep) and (not local_body or selected)
                    if replace_body:
                        for key in (*BODY, 'plain_text'):q[key] = incoming[key]
                        q['reviewed'] = False; q['answer_reviewed'] = False; q['body_edited'] = False
                    for key in FIELDS:
                        if key in BODY or key in ANSWER:continue
                        # A database imported before the type field existed has
                        # no baseline for it. Preserve any explicit local type.
                        if key == 'question_type' and key not in prior and existing.get(key) in QUESTION_TYPES and not selected:
                            continue
                        upstream_changed = fresh_hashes[key] != prior.get(key, current_hashes[key])
                        local_changed = current_hashes[key] != prior.get(key, current_hashes[key])
                        if (upstream_changed and not local_changed and not (keep and not prior)) or (selected and (upstream_changed or key in pending_fields)):q[key] = incoming[key]
                    upstream_answer = any(fresh_hashes[key] != prior.get(key,current_hashes[key]) for key in ANSWER)
                    local_answer = any(current_hashes[key] != prior.get(key,current_hashes[key]) for key in ANSWER)
                    if (upstream_answer and not local_answer and not (keep and not prior)) or (selected and (upstream_answer or any(key in pending_fields for key in ANSWER))):
                        for key in ANSWER:q[key] = incoming[key]
                    if replace_body:q['answer_reviewed'] = False
                    for key in ('source_pages','source_sha256','source_file'):q[key] = incoming[key]
                    if keep:
                        pending_fields = [key for key in FIELDS if q.get(key) != incoming.get(key)]
                        q['package_pending'] = {'incoming_hash':incoming['package_incoming_hash'],'fields':pending_fields,'incoming':{key:incoming[key] for key in FIELDS}}
                    else:q.pop('package_pending',None)
                    # Even a kept conflict advances the upstream baseline;
                    # future releases compare against the last received text.
                    q['package_baseline'] = incoming['package_baseline']
                    q['package_incoming_hash'] = incoming['package_incoming_hash']
                    q['revision'] = existing.get('revision', 1) + 1; q['updated_at'] = s.now()
                connection.execute('UPDATE questions SET payload=? WHERE id=?', (json.dumps(q, ensure_ascii=False), identity))
            result['question_ids'].append(identity)
        original_records = {item['id']: item for item in (old_dataset or {}).get('originals', [])}
        for item in document['originals']:
            original_records[item['id']] = {**item, **store_original(cached['binaries'][item['file']])}
        dataset = {**course, 'chapters': _merge_catalog(document['chapters'], old_dataset['chapters'] if old_dataset else []),
                   'originals': list(original_records.values()), 'digest': cached['digest']}
        connection.execute('INSERT INTO datasets(id,payload) VALUES (?,?) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload', (course['id'], json.dumps(dataset, ensure_ascii=False)))
    PREVIEWS.pop(token, None)
    return result


def catalog():
    from .catalog_structure import catalog_tree
    questions = s.all_items('questions'); datasets = s.all_items('datasets')
    by_source = {q['source_key']: q for q in questions}
    by_key = {q.get('package_source_key',q['source_key']): q for q in questions}
    ordered = []; seen = set()
    def append(q):
        if q and q['id'] not in seen: ordered.append(q); seen.add(q['id'])
    for course in legacy_catalog()['sources']:
        for chapter in course['chapters']:
            for lesson in chapter['lessons']:
                for key in lesson['source_keys']: append(by_source.get(key))
    for course in reversed(datasets):
        for chapter in course['chapters']:
            for lesson in chapter['lessons']:
                for section in lesson['sections']:
                    for key in section['question_ids']: append(by_key.get('course:'+course['id']+':'+key))
    courses = {course['id']: course for course in datasets}; original_cache = {}
    def originals(q):
        key = (q.get('course_id'), q.get('source_lesson'))
        if key not in original_cache:
            course = courses.get(key[0], {})
            original_cache[key] = catalog_originals(key[0], course.get('originals', []), key[1]) if course else []
        return original_cache[key]
    result = catalog_tree(ordered, originals)
    result['uncatalogued_count'] += len(questions)-len(seen)
    return result
