from pathlib import Path
from lxml import html as H
import sqlite3,json,hashlib,re,sys
Q=Path(__file__).resolve().parent;ROOT=Q.parents[1]
def records(path):
 with sqlite3.connect(path.resolve().as_uri()+'?mode=ro',uri=True)as c:return dict(c.execute('select id,payload from questions order by id'))
base=records(Q/'baseline.sqlite3');target=Q/'workspace/bank.sqlite3'if '--copy'in sys.argv else ROOT/'dev-runtime/test-data/workspace/bank.sqlite3';after=records(target)
assert len(base)==len(after)==1487 and [k for k in base if base[k]!=after[k]]==[1408]
a,b=json.loads(base[1408]),json.loads(after[1408]);allowed={'pages','stem_html','plain_text','revision','updated_at'}
assert all(a.get(k)==b.get(k)for k in a.keys()|b.keys()if k not in allowed)
assert b['revision']==a['revision']+1==3
for x,y in zip(a['pages'],b['pages']):
 for key in x.keys()|y.keys():
  if key!='html':assert x.get(key)==y.get(key),key
 text=lambda p:re.sub(r'\s+','',H.fragment_fromstring(p['html'],create_parent='div').text_content())
 assert text(x)==text(y),'Question text changed'
p=H.fragment_fromstring(b['pages'][0]['html'],create_parent='div');assert len(p.xpath('.//table'))==1
assert len(p.xpath('.//table//td'))==1 and len(p.xpath('.//table//th'))==0
assert p.xpath('.//table')[0].text_content().count('□')==6
assert len(p.xpath('.//table//br'))==1
assert b['pages'][1]==a['pages'][1],'Continuation table or material changed'
html=b['pages'][0]['html'];assert html.index('【整理数据】')<html.index('anchored-figure')<html.index('【分析数据】')
assert html.count('data-figure-id="test4-q21-p1-fig1"')==1
assert not(Q/'stale-should-not-exist.sqlite3').exists()and not(Q/'idempotent-should-not-exist.sqlite3').exists()
for path,sha in json.loads((Q/'protected.json').read_text('utf-8')).items():assert hashlib.sha256(Path(path).read_bytes()).hexdigest()==sha,path
with sqlite3.connect(target.resolve().as_uri()+'?mode=ro',uri=True)as c:
 search=c.execute('select search_text from question_index where question_id=1408').fetchone()[0]
 assert all(s in search for s in ['调查问卷','数字孪生','区块链'])
print(json.dumps({'target':str(target),'question_records_changed':[1408],'other_records_unchanged':1486,'revision':[a['revision'],b['revision']],'text_answers_review_source_and_assets':'preserved','survey_cells':1,'material_anchor':'after 整理数据, before 分析数据'},ensure_ascii=False,indent=2))
