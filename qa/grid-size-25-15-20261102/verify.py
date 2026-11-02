from pathlib import Path
import json,sqlite3,hashlib,zipfile,re
from lxml import etree as E
import pdfplumber
Q=Path(__file__).resolve().parent;R=Q.parents[1]
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing','a':'http://schemas.openxmlformats.org/drawingml/2006/main','r':'http://schemas.openxmlformats.org/officeDocument/2006/relationships'}
def images(path):
 with zipfile.ZipFile(path)as z:
  root=E.fromstring(z.read('word/document.xml'));rels={x.get('Id'):x.get('Target')for x in E.fromstring(z.read('word/_rels/document.xml.rels'))};out={}
  for p in root.xpath('//wp:inline',namespaces=ns):
   rid=p.find('.//a:blip',ns).get('{'+ns['r']+'}embed');data=z.read('word/'+rels[rid]);ex=p.find('wp:extent',ns)
   out[hashlib.sha256(data).hexdigest()]=[int(ex.get(k))/36000 for k in ['cx','cy']]
  return out
def tables(path):
 with sqlite3.connect(path.resolve().as_uri()+'?mode=ro',uri=True)as c:
  return {t:c.execute('select * from "'+t+'" order by rowid').fetchall()for(t,)in c.execute("select name from sqlite_master where type='table' and name not like 'sqlite_%'")}
assert tables(Q/'baseline.sqlite3')==tables(R/'dev-runtime/test-data/workspace/bank.sqlite3')
protected=json.loads((Q/'protected.json').read_text('utf-8'));assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest()==h for p,h in protected.items())
old=images(Q/'before.docx');new=images(Q/'service-exports/catalog-docx.docx');assert old.keys()==new.keys();assert len(new)==9
paper=json.loads((Q/'paper-before.json').read_text('utf-8'));h=re.search(r'/assets/([0-9a-f]+)',paper[2]['stem_html']).group(1)
assert abs(new[h][0]-47.5)<.0001;assert abs(new[h][1]-47.5*1028/1529)<.0001
for k in new:
 if k!=h:assert max(abs(a-b)for a,b in zip(old[k],new[k]))<.001,(k,old[k],new[k])
report=json.loads((Q/'service-exports/report.json').read_text('utf-8'));assert not report['visible_windows_created'];assert not report['exports'][0]['page_fit']['adjustments']
native={}
for name in ['catalog-pdf','basket-pdf']:
 with pdfplumber.open(Q/'service-exports'/f'{name}.pdf')as d:
  native[name]={'pages':len(d.pages),'text':[p.extract_text()for p in d.pages]}
assert native['catalog-pdf']['pages']==5
t=re.sub(r'\s','',native['catalog-pdf']['text'][0]);assert '9.现有一段旧围墙'in t and '第9题'in t
q9=t.split('9.现有一段旧围墙')[1];assert all(k in q9 for k in ['A.','B.','C.','D.'])
result={'policy':{'short_grid_scale':1.25,'solution_grid_scale':1.15},'q3_dimensions_mm':new[h],'other_eight_picture_sizes_and_all_media_unchanged':True,'protected_tables':len(tables(Q/'baseline.sqlite3')),'protected_files':len(protected),'native_pdf':native,'word_actual_render':'pending'}
(Q/'verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf-8');print('q3',new[h],'; other 8 image sizes unchanged; native pages',{k:v['pages']for k,v in native.items()},'; protected files',len(protected))
