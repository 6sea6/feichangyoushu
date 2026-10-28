"""Strict local JSON exchange. No provider, network request, or command execution."""
import hashlib
import json
import re
import time
import uuid
from html.parser import HTMLParser

from fastapi import HTTPException
from . import storage as s
from .importer import SAFE_TAGS, SAFE_ATTRS

FORMAT = 'math-bank-content'
FIELDS = ('title', 'knowledge', 'methods', 'difficulty', 'answer_html', 'latex', 'notes')
READ_ONLY = ('id', 'expected_revision', 'source_key', 'stem_html', 'pages')
PREVIEWS = {}
MAX_BYTES = 16 * 1024 * 1024

def error(message, errors=None, status=422):
    raise HTTPException(status, {'message': message, 'errors': errors or []})

def digest(question):
    return hashlib.sha256(json.dumps(question, sort_keys=True, ensure_ascii=False).encode()).hexdigest()

def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError('JSON包含重复字段：' + key)
        result[key] = value
    return result

class StrictHTML(HTMLParser):
    def handle_starttag(self, tag, attrs):
        if tag not in SAFE_TAGS:
            raise ValueError('答案包含不允许的HTML标签：' + tag)
        for key, value in attrs:
            if key == 'src' and tag == 'img':
                if not value or not re.fullmatch(r'/assets/[0-9a-f]{64}\.(png|jpg|webp|gif|svg)', value):
                    raise ValueError('答案图片只能引用已导入的本地/assets素材')
                if not (s.ASSETS / value.rsplit('/', 1)[-1]).is_file():
                    raise ValueError('答案引用的本地图片不存在')
            elif key not in SAFE_ATTRS:
                raise ValueError('答案包含不允许的HTML属性：' + key)
            if value and (re.search(r'javascript:|vbscript:|url\s*\(', value, re.I) or key in ('href','xlink:href')):
                raise ValueError('答案包含危险或外部引用')
    def handle_startendtag(self, tag, attrs):
        self.handle_starttag(tag, attrs)
    def handle_endtag(self, tag):
        if tag not in SAFE_TAGS:
            raise ValueError('答案包含不允许的HTML标签：' + tag)
    def handle_decl(self, decl):
        raise ValueError('答案不允许DOCTYPE或实体声明')
    def handle_pi(self, data):
        raise ValueError('答案不允许处理指令')

def template(question_ids=''):
    questions = s.all_items('questions')
    if question_ids.strip():
        try:
            ids = [int(value.strip()) for value in question_ids.split(',')]
            if any(value <= 0 for value in ids) or len(ids) != len(set(ids)): raise ValueError()
        except ValueError:
            error('题号应为不重复的正整数，以逗号分隔')
        available = {question['id']: question for question in questions}
        missing = [identity for identity in ids if identity not in available]
        if missing: error('题号不存在：' + ','.join(map(str, missing)))
        questions = [available[identity] for identity in ids]
    else:
        questions.sort(key=lambda question: question['id'])
    entries = []
    for question in questions:
        entries.append({
            'id': question['id'], 'expected_revision': question['revision'],
            'source_key': question['source_key'], 'stem_html': question['stem_html'],
            'pages': question.get('pages', []),
            **{field: question.get(field, [] if field in ('knowledge','methods') else 3 if field == 'difficulty' else '') for field in FIELDS},
        })
    return {'format': FORMAT, 'version': 1, 'questions': entries}

def preview(raw, normalize):
    if len(raw) > MAX_BYTES: error('JSON文件最大16MB', status=413)
    try:
        document = json.loads(raw.decode('utf-8-sig'), object_pairs_hook=unique_object,
                              parse_constant=lambda value: (_ for _ in ()).throw(ValueError('不允许非有限数值：' + value)))
    except (ValueError, UnicodeError, RecursionError) as exc:
        error('无法安全读取JSON：' + str(exc))
    if not isinstance(document, dict) or set(document) != {'format','version','questions'}:
        error('顶层仅允许format、version、questions字段')
    if document['format'] != FORMAT or type(document['version']) is not int or document['version'] != 1:
        error('填写文件格式或版本不支持')
    entries = document['questions']
    if not isinstance(entries, list) or not 1 <= len(entries) <= 2000:
        error('questions必须是包含1至2000题的数组')
    errors, proposed, visible, seen = [], [], [], set()
    for index, entry in enumerate(entries):
        identity = entry.get('id') if isinstance(entry, dict) else None
        def fail(field, message): errors.append({'index': index, 'id': identity, 'field': field, 'message': message})
        if not isinstance(entry, dict): fail('', '每题必须是对象'); continue
        unknown = set(entry) - set(FIELDS) - set(READ_ONLY)
        for field in sorted(unknown): fail(field, '非法字段；文件不能设置审核状态或执行命令')
        if type(identity) is not int or identity <= 0: fail('id', '必须提供现有题目的正整数ID'); continue
        if identity in seen: fail('id', '同一文件不能包含重复题号'); continue
        seen.add(identity)
        question = s.get('questions', identity)
        if question is None: fail('id', '题号不存在；本轮不支持新增题'); continue
        revision = entry.get('expected_revision')
        if type(revision) is not int or revision < 1: fail('expected_revision', '必须提供整数版本号')
        elif revision != question['revision']: fail('expected_revision', '版本已变化，请重新导出')
        if entry.get('source_key') != question['source_key']: fail('source_key', '原题来源标识不可改变且必须提供')
        for field in ('stem_html','pages'):
            if field in entry and entry[field] != question.get(field, [] if field == 'pages' else ''):
                fail(field, '原题题干、图片和页序为只读，禁止改写')
        patch = {field: entry[field] for field in FIELDS if field in entry}
        if not patch: fail('', '请至少提供一个可填写字段')
        for field, value in patch.items():
            if field in ('knowledge','methods'):
                if not isinstance(value, list) or len(value) > 100 or any(not isinstance(tag, str) or not tag.strip() or len(tag) > 100 for tag in value):
                    fail(field, '标签必须是最多100个非空短文本的数组')
                elif len(value) != len(set(value)): fail(field, '标签不能重复')
            elif field == 'difficulty':
                if type(value) is not int or value not in range(1,6): fail(field, '难度必须是1至5的整数')
            else:
                limit = 200 if field == 'title' else 100000 if field == 'answer_html' else 20000
                if not isinstance(value, str) or len(value) > limit or (field == 'title' and not value.strip()):
                    fail(field, f'必须是文本，最多{limit}字符' + ('且不能为空' if field == 'title' else ''))
                elif field == 'answer_html':
                    try: parser = StrictHTML(); parser.feed(value); parser.close()
                    except ValueError as exc: fail(field, str(exc))
        if any(item['index'] == index for item in errors): continue
        try: after = normalize(patch, question)
        except HTTPException as exc: fail('', str(exc.detail)); continue
        changes = [field for field in FIELDS if after.get(field) != question.get(field)]
        proposed.append({'id': identity, 'baseline': digest(question), 'revision': question['revision'], 'patch': patch})
        visible.append({'id': identity, 'title': question['title'], 'expected_revision': question['revision'],
                        'stem_html': question['stem_html'], 'changed_fields': changes,
                        'before': {field: question.get(field, [] if field in ('knowledge','methods') else '') for field in FIELDS},
                        'after': {field: after.get(field, [] if field in ('knowledge','methods') else '') for field in FIELDS},
                        'answer_changed': 'answer_html' in changes})
    if errors: error('填写文件未通过校验，未修改任何题目', errors)
    with s.LOCK:
        for key in list(PREVIEWS):
            if PREVIEWS[key]['expires'] < time.time(): del PREVIEWS[key]
        if len(PREVIEWS) >= 20: error('待确认预览过多，请完成当前预览后再上传')
        identity = uuid.uuid4().hex
        PREVIEWS[identity] = {'expires': time.time()+1800, 'proposed': proposed}
    return {'preview_id': identity, 'expires_in': 1800, 'count': len(visible), 'questions': visible}

def apply_preview(body, normalize):
    if not isinstance(body, dict) or set(body) != {'preview_id','reviewed_ids','answer_reviewed_ids'}:
        error('确认仅允许preview_id、reviewed_ids、answer_reviewed_ids字段')
    if not isinstance(body['preview_id'], str): error('preview_id必须为文本')
    with s.LOCK:
        saved = PREVIEWS.get(body['preview_id'])
        if not saved or saved['expires'] < time.time(): error('预览已过期或服务已重启，请重新上传', status=409)
        ids = {item['id'] for item in saved['proposed']}
        for field in ('reviewed_ids','answer_reviewed_ids'):
            values = body[field]
            if not isinstance(values, list) or any(type(value) is not int for value in values) or len(values) != len(set(values)) or not set(values) <= ids:
                error(field+'必须是不重复的当前预览题号数组')
        if set(body['reviewed_ids']) != ids: error('请逐题勾选确认所有改动后再保存')
        answers = set(body['answer_reviewed_ids'])
        with s.connect() as connection:
            connection.execute('BEGIN IMMEDIATE')
            updates = []
            for item in saved['proposed']:
                row = connection.execute('SELECT payload FROM questions WHERE id=?',(item['id'],)).fetchone()
                current = dict(json.loads(row['payload']), id=item['id']) if row else None
                if current is None or current['revision'] != item['revision'] or digest(current) != item['baseline']:
                    error('题目已变化，整个批次未保存，请重新导出并校对', [{'id':item['id'],'field':'expected_revision','message':'版本冲突'}], status=409)
                updated = normalize(item['patch'], current)
                updated['reviewed'] = True
                if item['id'] in answers:
                    if not updated.get('answer_html','').strip(): error('空答案不能标记为已核验')
                    updated['answer_reviewed'] = True
                updates.append((item['id'], updated))
            for identity, updated in updates:
                updated.pop('id', None)
                connection.execute('UPDATE questions SET payload=? WHERE id=?', (json.dumps(updated,ensure_ascii=False),identity))
        del PREVIEWS[body['preview_id']]
    return {'ok': True, 'updated': len(updates), 'question_ids': [identity for identity, _ in updates]}
