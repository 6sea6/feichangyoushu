from pathlib import Path
import sqlite3,json,zipfile,hashlib,io
from lxml import etree as E
from PIL import Image
Q=Path(__file__).resolve().parent;R=Q.parents[1]
db=R/'dev-runtime/test-data/workspace/bank.sqlite3'
with sqlite3.connect(db.resolve().as_uri()+'?mode=ro',uri=True)as c:
 rows=[dict(json.loads(p),id=i)for i,p in c.execute('select id,payload from questions')]
paper=[q for q in rows if q.get('lesson')=='第8周周末作业 (1)']
print('lessons',[(q['id'],q.get('source_key'),q.get('lesson'))for q in rows if '第8周' in q.get('lesson','')][:30])
if not paper:paper=[q for q in rows if '第8周' in q.get('lesson','')]
paper.sort(key=lambda q:int(q['source_key'].rsplit('q',1)[1]))
(Q/'paper.json').write_text(json.dumps(paper,ensure_ascii=False,indent=2),'utf-8')
for i in [4,5]:
 q=paper[i];print('QUESTION',i+1,'id',q['id'],'print',json.dumps(q.get('print_layout'),ensure_ascii=False),'edited',q.get('body_edited'));print('STEM',q.get('stem_html','')[:14000])
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing','a':'http://schemas.openxmlformats.org/drawingml/2006/main','r':'http://schemas.openxmlformats.org/officeDocument/2006/relationships'}
path=Path('D:/实验/wen/目前/第8周周末作业 (1).docx')
with zipfile.ZipFile(path)as z:
 doc=E.fromstring(z.read('word/document.xml'));rels=E.fromstring(z.read('word/_rels/document.xml.rels'));targets={r.get('Id'):r.get('Target')for r in rels}
 for pic in doc.findall('.//wp:inline',ns):
  parent=pic
  while parent is not None and parent.tag!='{'+ns['w']+'}tbl':parent=parent.getparent()
  text=''.join(parent.itertext())[:200]if parent is not None else ''
  rid=pic.find('.//a:blip',ns).get('{'+ns['r']+'}embed');data=z.read('word/'+targets[rid]);px=Image.open(io.BytesIO(data)).size;ext=pic.find('wp:extent',ns)
  print('PICTURE',text,px,tuple(round(int(ext.get(k))/36000,4)for k in ['cx','cy']),hashlib.sha256(data).hexdigest()[:12])
