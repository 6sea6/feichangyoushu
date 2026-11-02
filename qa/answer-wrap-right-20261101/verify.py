from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import sqlite3,json,hashlib
Q=Path(__file__).resolve().parent;ROOT=Q.parents[1]
N={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','m':'http://schemas.openxmlformats.org/officeDocument/2006/math','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing','a':'http://schemas.openxmlformats.org/drawingml/2006/main','r':'http://schemas.openxmlformats.org/officeDocument/2006/relationships'}
def doc(path):
 with ZipFile(path)as z:
  root=E.fromstring(z.read('word/document.xml'));rels={x.get('Id'):x.get('Target')for x in E.fromstring(z.read('word/_rels/document.xml.rels'))};images=[]
  for d in root.xpath('//w:drawing',namespaces=N):
   extent=d.find('.//wp:extent',N);target=rels[d.find('.//a:blip',N).get('{'+N['r']+'}embed')];target=target.lstrip('/')if target.startswith('/')else'word/'+target
   images.append([hashlib.sha256(z.read(target)).hexdigest(),extent.get('cx'),extent.get('cy')])
  return root,images
old,a=doc(Q/'before.docx');new,b=doc(Q/'service-exports/catalog-docx.docx');assert a==b
math=lambda r:[E.tostring(n,method='c14n')for n in r.xpath('//m:oMath',namespaces=N)]
assert math(old)==math(new)
text=lambda p:''.join(p.xpath('.//w:t/text()|.//m:t/text()',namespaces=N))
stem=lambda r:next(p for p in r.xpath('//w:p',namespaces=N)if '铁路隧道' in text(p))
old_p,new_p=stem(old),stem(new);assert text(old_p)==text(new_p)
right=lambda p:p.xpath('./w:pPr/w:tabs/w:tab[@w:val="right"]',namespaces=N)
assert not right(old_p)and right(new_p);assert not new_p.xpath('.//w:br',namespaces=N)
model=json.loads((Q/'accepted/feedback-model.json').read_text('utf-8'))
slots=[x for b in model['questions'][0]['blocks']if b['kind']=='paragraph'for x in b['content']if x['kind']=='answer_slot']
assert len(slots)==1 and slots[0]['right_align']['new_line']and slots[0]['right_align']['inset_mm']>0
def records(path):
 with sqlite3.connect(path.resolve().as_uri()+'?mode=ro',uri=True)as c:return c.execute('select id,payload from questions order by id').fetchall()
baseline=records(Q/'baseline.sqlite3');assert records(Q/'workspace/bank.sqlite3')==baseline==records(ROOT/'dev-runtime/test-data/workspace/bank.sqlite3')
protected=json.loads((Q/'protected.json').read_text('utf-8'))
transient={p:sha for p,sha in protected.items()if Path(p).name.startswith('~$')}
protected={p:sha for p,sha in protected.items()if p not in transient}
# Office owner-lock files disappear when their document closes; they are not
# original documents. Preserve the initial manifest and record the exclusion.
(Q/'excluded-owner-locks.json').write_text(json.dumps(list(transient),ensure_ascii=False,indent=2),'utf-8')
for p,sha in protected.items():assert hashlib.sha256(Path(p).read_bytes()).hexdigest()==sha,p
report=json.loads((Q/'verification.json').read_text('utf-8'));report['unchanged_question_records']=len(baseline)
report['protected_files']=len(protected)
if(Q/'wps-verification.json').exists():report['wps']=json.loads((Q/'wps-verification.json').read_text('utf-8'))
(Q/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8')
print({'questions_unchanged':len(baseline),'images_unchanged':len(a),'stem_and_math_unchanged':True,'wps':report['wps']if isinstance(report['wps'],str)else report['wps']['status']})
