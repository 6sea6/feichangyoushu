"""Read only the feedback HTML's selected questions; create an isolated v2 fixture."""
import hashlib
import json
from pathlib import Path
import re
import sqlite3
import sys
import zipfile
from html.parser import HTMLParser

feedback, workspace, output = map(Path, sys.argv[1:4])
number = sys.argv[4]
output.mkdir(parents=True, exist_ok=True)
original_hash = hashlib.sha256(feedback.read_bytes()).hexdigest()
data = json.loads(re.search(r'<script[^>]+id="course-data"[^>]*>(.*?)</script>', feedback.read_text(encoding='utf-8'), re.S)[1])
selected_pages={key for key,value in data['pages'].items() if value['kind']=='question' and value['counter'].startswith(number+' / ')}
assert selected_pages
identities=[]
database=sqlite3.connect((workspace/'bank.sqlite3').as_uri()+'?mode=ro',uri=True)
database.execute('BEGIN')
for identity,payload in database.execute('SELECT id,payload FROM questions ORDER BY id'):
    record=json.loads(payload)
    known={page['id'] for field in ['pages','source_pages'] for page in (record.get(field) or [])}
    if known & selected_pages:identities.append(identity)
assert len(identities)==1
records = []
hashes = {}
for identity in identities:
    payload = database.execute('SELECT payload FROM questions WHERE id=?', (identity,)).fetchone()[0]
    hashes[str(identity)] = hashlib.sha256(payload.encode()).hexdigest()
    record = json.loads(payload)
    record['id'] = identity
    records.append(record)
database.close()

assets = set()
class Images(HTMLParser):
    def handle_starttag(self, tag, attrs):
        if tag == 'img':
            source = dict(attrs).get('src', '')
            assert re.fullmatch(r'/assets/[0-9a-f]{64}\.(png|jpg|gif|webp|svg)', source), source
            assets.add(source[1:])

manifest = {'format':'math-bank-course','version':2,
    'course':{'id':'selected-feedback-fixture','title':data['title'],'revision':1,
              'catalog':{'source':{'id':'selected-feedback','title':data['title']},'paths':{},'section_sources':{}}},
    'chapters':[], 'questions':[], 'assets':[], 'originals':[]}
groups = {}
for index, record in enumerate(records):
    path = record['catalog_path']
    source = record.get('catalog_source') or {'id':path[0]['id'],'title':path[0]['title']}
    group_key = json.dumps([path, source], ensure_ascii=False, sort_keys=True)
    if group_key not in groups:
        group_id = hashlib.sha256(group_key.encode()).hexdigest()
        section = {'id':'s'+group_id,'title':path[-1]['title'],'question_ids':[]}
        groups[group_key] = section
        manifest['chapters'].append({'id':'c'+group_id,'title':path[1]['title'], 'lessons':[
            {'id':'l'+group_id,'title':path[2]['title'],'sections':[section]}]})
        manifest['course']['catalog']['paths'][section['id']] = path
        manifest['course']['catalog']['section_sources'][section['id']] = source
    qid = 'q'+str(record['id'])
    groups[group_key]['question_ids'].append(qid)
    content = {key: record[key] for key in ['stem_html','pages','source_pages','notes','latex','body_edited','reviewed',
        'source_image','source_page_image','ocr_text','transcription_status','transcription_warnings','needs_image_review','needs_formula_review']
        if record.get(key) is not None}
    if not content.get('pages'):
        content['pages'] = [{'id':qid+'body','html':record['stem_html']}]
    question = {'id':qid,'source_key':record['source_key'],'pages':record.get('course_layout') or [{'id':qid+'semantic','html':''}], 'current_content':content}
    question.update({key:record[key] for key in ['number','question_type','knowledge','methods','difficulty','answer_html','answer_reviewed','print_layout','classroom_layout'] if record.get(key) is not None})
    for markup in [content['stem_html'],question.get('answer_html','')] + [p['html'] for p in content['pages']] + [p['html'] for p in content.get('source_pages',[])]:
        Images().feed(markup)
    for page in question['pages']:
        for figure in page.get('figures',[]):
            assets.add(figure['src'][1:])
    for field in ['source_image','source_page_image']:
        if content.get(field): assets.add(content[field][1:])
    manifest['questions'].append(question)
manifest['assets'] = [{'id':'a'+hashlib.sha256(name.encode()).hexdigest(),'file':name,'approved_revision':1} for name in sorted(assets)]
with zipfile.ZipFile(output/'selected.zip','w',zipfile.ZIP_DEFLATED) as archive:
    archive.writestr('manifest.json',json.dumps(manifest,ensure_ascii=False,separators=(',',':')))
    for name in sorted(assets):
        source = workspace/name
        assert hashlib.sha256(source.read_bytes()).hexdigest() == source.stem
        archive.write(source,name)
assert hashlib.sha256(feedback.read_bytes()).hexdigest() == original_hash
(output/'input-proof.json').write_text(json.dumps({'feedback':str(feedback),'original_sha256':original_hash,
    'selected_ids':identities,'questions':len(records),'assets':len(assets),'source_question_payload_hashes':hashes,
    'asset_sha256':{name:hashlib.sha256((workspace/name).read_bytes()).hexdigest() for name in sorted(assets)},
    'scope':'read-only source selection; native preview imports into its own temporary workspace'},ensure_ascii=False,indent=2),encoding='utf-8')
print(json.dumps({'questions':len(records),'assets':len(assets),'fixture':str(output/'selected.zip')},ensure_ascii=True))
