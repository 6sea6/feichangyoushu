from pathlib import Path
from zipfile import ZipFile
from collections import Counter
from lxml import etree as E
import json,hashlib,sqlite3,re
import pdfplumber
Q=Path(__file__).resolve().parent;R=Q.parents[1]
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing','a':'http://schemas.openxmlformats.org/drawingml/2006/main','r':'http://schemas.openxmlformats.org/officeDocument/2006/relationships','m':'http://schemas.openxmlformats.org/officeDocument/2006/math'}
def read(n):return json.loads((Q/n).read_text('utf-8'))
def tables(p):
 with sqlite3.connect(p.resolve().as_uri()+'?mode=ro',uri=True)as c:
  return {t:c.execute('select * from "'+t+'" order by rowid').fetchall()for(t,)in c.execute("select name from sqlite_master where type='table' and name not like 'sqlite_%'")}
def docx(p):
 with ZipFile(p)as z:
  root=E.fromstring(z.read('word/document.xml'));rels={r.get('Id'):r.get('Target')for r in E.fromstring(z.read('word/_rels/document.xml.rels'))}
  body=root.find('w:body',ns);body.remove(body[0])
  text=Counter(''.join(root.xpath('//w:t/text()',namespaces=ns)));math=Counter(E.tostring(e,method='c14n')for e in root.xpath('//m:oMath',namespaces=ns));images={}
  for p in root.xpath('//wp:inline',namespaces=ns):
   rid=p.find('.//a:blip',ns).get('{'+ns['r']+'}embed');data=z.read('word/'+rels[rid]);ex=p.find('wp:extent',ns)
   images[hashlib.sha256(data).hexdigest()]=[int(ex.get(k))/36000 for k in ['cx','cy']]
  return {'text':text,'math':math,'images':images}
assert tables(Q/'baseline.sqlite3')==tables(R/'dev-runtime/test-data/workspace/bank.sqlite3')
protected=read('protected.json');assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest()==h for p,h in protected.items())
old=docx(Q/'before.docx');new=docx(Q/'service-exports/catalog-docx.docx')
assert old['text']==new['text'],(old['text']-new['text'],new['text']-old['text'])
assert old['math']==new['math'];assert old['images'].keys()==new['images'].keys()
changes={h:{'old':old['images'][h],'new':size}for h,size in new['images'].items()if max(abs(a-b)for a,b in zip(size,old['images'][h]))>.001}
# Previous grid request is an independent, already authorized change: +20% -> +25% for short grids.
grid_hashes={re.search(r'/assets/([0-9a-f]+)',p['stem_html']).group(1)for p in read('paper-before.json')if p['question_type']in ['选择题','填空题']and any(f['role']=='grid'for f in (p.get('print_layout')or{}).get('figures',[]))}
assert changes.keys()==grid_hashes,(changes,grid_hashes)
for h,c in changes.items():assert all(abs(b/a-1.25/1.20)<1e-5 for a,b in zip(c['old'],c['new']))
report=read('service-exports/report.json');assert not report['visible_windows_created'];assert len(report['exports'])==4
assert report['exports'][0]['page_fit']==report['exports'][1]['page_fit'];assert report['exports'][2]['page_fit']==report['exports'][3]['page_fit']
baseline=read('baseline-accepted/paper-fit.json');chosen=read('accepted/paper-fit.json')
def group(r):return [c for c in r['figure_layout']['candidates']if c['first_question']==5 and c['last_question']==6 and c['layout']=='shared-row']
assert not group(baseline);assert group(chosen)
assert any(c['selected']for c in group(chosen))
assert not chosen['adjustments']
native={}
for name in ['catalog-pdf','basket-pdf']:
 with pdfplumber.open(Q/'service-exports'/f'{name}.pdf')as d:
  native[name]={'pages':len(d.pages),'text':[p.extract_text()for p in d.pages]}
result={'protected_tables':len(tables(Q/'baseline.sqlite3')),'protected_files':len(protected),'content_formula_and_media_unchanged':True,'dimension_changes_from_prior_grid_setting':changes,'new_candidate':group(chosen),'before_occupied':baseline['figure_layout']['selected']['occupied_height_mm'],'after_occupied':chosen['figure_layout']['selected']['occupied_height_mm'],'native_pdf':native,'wps_rendering':'pending'}
(Q/'verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf-8');print(json.dumps({k:v for k,v in result.items()if k!='native_pdf'},ensure_ascii=False,indent=2))
