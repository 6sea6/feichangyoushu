from pathlib import Path
from zipfile import ZipFile
from collections import Counter
from lxml import etree as E
import json,hashlib,sqlite3,re,logging
import pdfplumber
logging.getLogger('pdfminer').setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent;R=Q.parents[1]
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing','m':'http://schemas.openxmlformats.org/officeDocument/2006/math'}
def load(p):return json.loads(p.read_text('utf-8-sig'))
def tables(p):
 with sqlite3.connect(p.resolve().as_uri()+'?mode=ro',uri=True)as c:
  return {t:c.execute('select * from "'+t+'" order by rowid').fetchall()for(t,)in c.execute("select name from sqlite_master where type='table' and name not like 'sqlite_%'")}
assert tables(Q/'baseline.sqlite3')==tables(R/'dev-runtime/test-data/workspace/bank.sqlite3')
protected=load(Q/'protected.json');assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest()==h for p,h in protected.items())
def doc(path):
 with ZipFile(path)as z:
  d=E.fromstring(z.read('word/document.xml'));body=d.find('w:body',ns);body.remove(body[0])
  return {'text':Counter(''.join(d.xpath('//w:t/text()',namespaces=ns))),'math':Counter(E.tostring(m,method='c14n')for m in d.xpath('//m:oMath',namespaces=ns)),'sizes':[tuple(e.get(k)for k in ['cx','cy'])for e in d.xpath('//wp:extent',namespaces=ns)],'answer_lines':len(d.xpath('//w:spacing[@w:line="312"]',namespaces=ns)),'media':{n:hashlib.sha256(z.read(n)).hexdigest()for n in z.namelist()if n.startswith('word/media/')or n=='word/styles.xml'},'xml':d}
old=doc(Q/'before.docx');new=doc(Q/'service-exports/catalog-docx.docx')
for k in ['text','math','sizes','answer_lines','media']:assert old[k]==new[k],k
r=load(Q/'service-exports/report.json');assert not r['visible_windows_created']
for i in range(0,len(r['exports']),2):assert r['exports'][i]['page_fit']==r['exports'][i+1]['page_fit']
fit=r['exports'][0]['page_fit'];assert not fit['adjustments']
pair=next(c for c in fit['figure_layout']['candidates']if c['layout']=='adjacent-sides'and c['selected'])
assert(pair['first_question'],pair['last_question'])==(8,9)
for profile in ['natural','conservative']:
 assert fit['figure_layout']['selected']['pages'][profile]<=fit['figure_layout']['baseline']['pages'][profile]
def gap_and_boxes(path,first=8):
 with pdfplumber.open(path)as d:
  p=d.pages[0];q8=p.search(str(first)+r'\.')[0];q9=p.search(str(first+1)+r'\.')[0]
  opts=[v for v in p.search(r'[ABCD]\.')if q8['top']<v['top']<q9['top']]
  assert len(opts)==4
  caps=[p.search(r'第\s*'+str(n)+r'\s*题')[0]for n in [first,first+1]]
  imgs=sorted([im for im in p.images if im['x0']>p.width/2 and im['top']>q8['top']-20],key=lambda im:im['top'])[-2:]
  assert len(imgs)==2
  factor=25.4/72
  boxes=[{k:im[k]*factor for k in ['x0','x1','top','bottom']}for im in imgs]
  center=[(im['top']+im['bottom'])/2 for im in imgs]
  end9=max(v['bottom']for v in p.search(r'[ABCD]\.')if v['top']>q9['top'])
  assert q8['top']<center[0]<max(v['bottom']for v in opts)
  assert q9['top']<center[1]<end9
  return {'pages':len(d.pages),'text_gap_mm':(q9['top']-max(v['bottom']for v in opts))*factor,'caption8_to_picture9_mm':(imgs[1]['top']-caps[0]['bottom'])*factor,'images_mm':boxes}
before=gap_and_boxes(Q/'before-wps.pdf');after=gap_and_boxes(Q/'wps/catalog-docx.pdf')
assert before['text_gap_mm']-after['text_gap_mm']>5
assert 3<after['text_gap_mm']<9
assert after['caption8_to_picture9_mm']>1
assert after['pages']==before['pages']==5
native=gap_and_boxes(Q/'service-exports/catalog-pdf.pdf');assert native['pages']==5
with pdfplumber.open(Q/'service-exports/catalog-pdf.pdf')as d:
 assert not d.pages[0].search(r'10\.')
 assert d.pages[1].search(r'10\.'),"Do not orphan the following question's first line after compacting the pair"
basket={}
for label,path in [('native',Q/'service-exports/basket-pdf.pdf'),('wps',Q/'wps/basket-docx.pdf')]:
 basket[label]=gap_and_boxes(path,1);assert basket[label]['pages']==1
with pdfplumber.open(Q/'wps/catalog-docx.pdf')as d:
 p=d.pages[1];a=p.search('度数为')[0];b=p.search('取值范围是')[0];c=p.search('在平面直')[0]
 first15=next(v for v in p.chars if v['text']=='已'and 125<v['top']*25.4/72<135)
 tail={'14_to_15_mm':(first15['top']-a['bottom'])*25.4/72,'15_to_16_mm':(c['top']-b['bottom'])*25.4/72}
 assert 4<tail['15_to_16_mm']<6.5
result={'status':'passed in inspected scope','protected_tables':len(tables(Q/'baseline.sqlite3')),'protected_files':len(protected),'source_questions':len(load(Q/'paper-before.json')),'docx_text_formula_sizes_media_styles_answer_lines_unchanged':True,'answer_lines':new['answer_lines'],'wps_before':before,'wps_after':after,'native_after':native,'basket':basket,'prior_tail_spacing':tail,'selected_candidate':pair,'scope':'WPS and native PDF. Microsoft Word not tested; source workspace and external Word unchanged.'}
(Q/'verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf8');print(json.dumps(result,ensure_ascii=False,indent=2))
