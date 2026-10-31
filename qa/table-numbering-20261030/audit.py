from pathlib import Path
import sqlite3,json,hashlib,sys
from lxml import etree,html
ROOT=Path(__file__).resolve().parents[2];QA=Path(__file__).resolve().parent
mode=sys.argv[1] if len(sys.argv)>1 else 'isolated'
before=json.loads((QA/'before.json').read_text('utf-8'));patch=json.loads((QA/'patch.json').read_text('utf-8'))
folder=QA/'verified-workspace' if mode=='isolated' else ROOT/'dev-runtime/test-data/workspace'
c=sqlite3.connect((folder/'bank.sqlite3').as_uri()+'?mode=ro',uri=True)
rows=list(c.execute('select id,source_key,payload from questions order by id'))
changed=[i for i,key,raw in rows if hashlib.sha256(raw.encode()).hexdigest()!=before['questions'][str(i)]]
assert len(rows)==before['count']==1487 and changed==[patch['id']],changed
q=next(json.loads(raw) for i,key,raw in rows if i==patch['id']);old=before['target']
allowed={'pages','stem_html','plain_text','body_edited','revision','updated_at'}
fields=[k for k in set(old)|set(q) if old.get(k)!=q.get(k)]
assert set(fields)<=allowed,fields
assert q['revision']==old['revision']+1 and q['reviewed']==old['reviewed'] and q['answer_reviewed']==old['answer_reviewed']
tree=html.fragment_fromstring(q['stem_html'],create_parent='div');oldtree=html.fragment_fromstring(old['stem_html'],create_parent='div')
assert tree.xpath('.//caption/text()')==['表1','表2']
assert '如右表' not in q['stem_html'] and '如下表' not in q['stem_html']
for query in ['.//th|.//td','.//math']:
    def canonical(node):
        return (node.tag,sorted((k,v) for k,v in node.attrib.items() if k!='xmlns'),node.text,tuple(canonical(x) for x in node),node.tail)
    assert [canonical(x) for x in oldtree.xpath(query)]==[canonical(x) for x in tree.xpath(query)],query
for name,original in before['personal_tables'].items():assert [list(row) for row in c.execute('select * from "'+name+'"')]==original,name
c.close()
for filename,digest in before['protected'].items():
    with Path(filename).open('rb') as f:assert hashlib.file_digest(f,'sha256').hexdigest()==digest,filename
report={'questions':len(rows),'changed':len(changed),'unchanged':len(rows)-len(changed),'changed_fields':sorted(fields),'approved_files_and_packages_unchanged':len(before['protected']),'personal_tables_unchanged':len(before['personal_tables']),'caption_order':['表1','表2'],'formula_and_cell_content_unchanged':True}
(QA/(mode+'-audit.json')).write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8');print(json.dumps(report,ensure_ascii=False))
