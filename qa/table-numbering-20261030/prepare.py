"""Snapshot the authorized workspace read-only and prepare one narrow edit."""
from pathlib import Path
import sqlite3,json,hashlib,re,copy
from lxml import etree,html

ROOT=Path(__file__).resolve().parents[2];QA=Path(__file__).resolve().parent
LIVE=ROOT/'dev-runtime/test-data/workspace';DB=LIVE/'bank.sqlite3'
def digest(p):
    with p.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
def dump(p,v):p.write_text(json.dumps(v,ensure_ascii=False,indent=2),'utf-8')

if (QA/'before.json').exists():raise RuntimeError('Snapshot already exists; do not replace the baseline')
con=sqlite3.connect(DB.as_uri()+'?mode=ro',uri=True)
rows=list(con.execute('select id,source_key,payload from questions order by id'))
target=next((i,k,json.loads(raw)) for i,k,raw in rows if k=='course:g7-tests-20261030:test4-q10')
identity,key,original=target
assert len(rows)==1487 and original['revision']==1 and not original['body_edited']
protected={str(p):digest(p) for group in [LIVE/'assets',LIVE/'originals',ROOT/'题库数据包'] for p in group.rglob('*') if p.is_file()}
snapshot={'questions':{str(i):hashlib.sha256(raw.encode()).hexdigest() for i,k,raw in rows},'protected':protected,'target':original,'id':identity,'count':len(rows),'personal_tables':{}}
for (name,) in con.execute("select name from sqlite_master where type='table' and name not like 'sqlite_%'"):
    if name not in ['questions','question_index','question_catalog','question_knowledge','question_methods','workspace_meta']:
        snapshot['personal_tables'][name]=list(con.execute('select * from "'+name+'"'))
isolated=QA/'isolated-workspace';isolated.mkdir()
copy_db=sqlite3.connect(isolated/'bank.sqlite3');con.backup(copy_db);copy_db.close();con.close()
pages=copy.deepcopy(original['pages']);counter=0
for page in pages:
    raw=page['html'];assert '<caption' not in raw
    raw=raw.replace('如右表','如表1',1).replace('如下表','如表2',1)
    def caption(m):
        global counter
        counter+=1
        return m[0]+f'<caption>表{counter}</caption>'
    page['html']=re.sub(r'<table(?:\s[^>]*)?>',caption,raw)
assert counter==2
before=html.fragment_fromstring(''.join(p['html'] for p in original['pages']),create_parent='div')
after=html.fragment_fromstring(''.join(p['html'] for p in pages),create_parent='div')
assert [etree.tostring(x) for x in before.xpath('.//td|.//th')]==[etree.tostring(x) for x in after.xpath('.//td|.//th')]
assert [etree.tostring(x) for x in before.xpath('.//math')]==[etree.tostring(x) for x in after.xpath('.//math')]
dump(QA/'before.json',snapshot)
dump(QA/'patch.json',{'id':identity,'source_key':key,'expected_revision':original['revision'],'changes':{'pages':pages,'reviewed':original['reviewed'],'answer_reviewed':original['answer_reviewed']}})
print(json.dumps({'questions':len(rows),'target_id':identity,'revision':original['revision'],'tables':counter,'protected_files':len(protected)},ensure_ascii=False))
