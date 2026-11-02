from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import json,hashlib,sqlite3,logging,re
import pdfplumber
logging.getLogger('pdfminer').setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent;R=Q.parents[1];P=Q.parent/'week8-rule-audit-20261102'
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'}
def read(n):return json.loads((Q/n).read_text('utf-8'))
def tables(p):
 with sqlite3.connect(p.resolve().as_uri()+'?mode=ro',uri=True)as c:
  return {t:c.execute('select * from "'+t+'" order by rowid').fetchall()for(t,)in c.execute("select name from sqlite_master where type='table' and name not like 'sqlite_%'")}
assert tables(Q/'baseline.sqlite3')==tables(R/'dev-runtime/test-data/workspace/bank.sqlite3')
protected=read('protected.json');assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest()==h for p,h in protected.items())
with ZipFile(Q/'before.docx')as old,ZipFile(Q/'service-exports/catalog-docx.docx')as new:
 assert old.namelist()==new.namelist()
 for n in old.namelist():
  if n=='docProps/core.xml':
   assert re.sub(rb'generator_revision=[0-9a-f]{64}',b'generator_revision=verified',old.read(n))==re.sub(rb'generator_revision=[0-9a-f]{64}',b'generator_revision=verified',new.read(n))
  elif n!='word/document.xml':assert old.read(n)==new.read(n),n
 a=E.fromstring(old.read('word/document.xml'));b=E.fromstring(new.read('word/document.xml'))
 changes=[]
 for x,y in zip(a.iter(),b.iter()):
  assert x.tag==y.tag and x.text==y.text and x.tail==y.tail
  for k in set(x.attrib)|set(y.attrib):
   if x.get(k)!=y.get(k):
    assert k=='{'+ns['w']+'}w' and x.tag in ['{'+ns['w']+'}gridCol','{'+ns['w']+'}tcW'],(x.tag,k,x.attrib,y.attrib)
    changes.append({'element':E.QName(x).localname,'old':x.get(k),'new':y.get(k)})
    y.set(k,x.get(k))
 assert changes and E.tostring(a,method='c14n')==E.tostring(b,method='c14n')
report=read('service-exports/report.json');assert not report['visible_windows_created'];assert len(report['exports'])==4
assert report['exports'][0]['page_fit']==report['exports'][1]['page_fit'];assert report['exports'][2]['page_fit']==report['exports'][3]['page_fit']
chosen=read('accepted/paper-fit.json');baseline=json.loads((P/'accepted/paper-fit.json').read_text('utf-8'))
assert chosen['figure_layout']['selected']==baseline['figure_layout']['selected']
assert any(c['first_question']==5 and c['last_question']==6 and c['layout']=='shared-row'and c['selected']for c in chosen['figure_layout']['candidates'])
assert not chosen['adjustments']
native={}
for name,expected in [('catalog-pdf',4),('basket-pdf',1)]:
 with pdfplumber.open(Q/'service-exports'/f'{name}.pdf')as d:
  assert len(d.pages)==expected
  row=d.pages[0].images;assert len(row)==2
  left=min(im['x0']for im in row)*25.4/72-17.5;right=192.5-max(im['x1']for im in row)*25.4/72
  # Native WebView PDF uses quantised page/image coordinates (its A4 width
  # is 209.889mm). Compare the group centre with a 0.15mm tolerance, rather
  # than treating one pixel of outer-edge rounding as a new layout rule.
  assert abs((left-right)/2)<.15,(left,right)
  native[name]={'pages':len(d.pages),'first_row_outer_blank_mm':[left,right],'group_center_error_from_nominal_mm':(left-right)/2,'text':[p.extract_text()for p in d.pages]}
result={'protected_tables':len(tables(Q/'baseline.sqlite3')),'protected_files':len(protected),'docx_width_only_changes':changes,'all_other_docx_parts_and_picture_sizes_unchanged':True,'layout_score_and_pagination_unchanged':True,'native_pdf':native,'wps_rendering':'pending'}
(Q/'verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf-8');print('Passed:',len(changes),'width-only DOCX attributes;',len(protected),'protected files unchanged; native row outer blanks',{k:v['first_row_outer_blank_mm']for k,v in native.items()})
