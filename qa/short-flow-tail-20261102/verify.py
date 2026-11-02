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
p=next(p for p in new['xml'].xpath('//w:p',namespaces=ns)if ''.join(p.xpath('.//w:t/text()',namespaces=ns)).startswith('16.'))
assert p.find('w:pPr/w:spacing',ns).get('{'+ns['w']+'}before')=='0'
for directory in [Q/'service-exports',Q/'choice-case/service-exports']:
 r=load(directory/'report.json');assert not r['visible_windows_created']
 for i in range(0,len(r['exports']),2):assert r['exports'][i]['page_fit']==r['exports'][i+1]['page_fit']
assert not load(Q/'service-exports/report.json')['exports'][0]['page_fit']['adjustments']
with pdfplumber.open(Q/'after-wps.pdf')as d:
 assert len(d.pages)==5;p=d.pages[1]
 a=p.search('度数为')[0];b=p.search('取值范围是')[0];c=p.search('在平面直')[0]
 first15=next(v for v in p.chars if v['text']=='已'and 125<v['top']*25.4/72<135)
 gaps={'14_to_15_mm':(first15['top']-a['bottom'])*25.4/72,'15_to_16_mm':(c['top']-b['bottom'])*25.4/72}
 assert 4<gaps['15_to_16_mm']<6.5
 t=re.sub(r'\s','',d.pages[0].extract_text());assert '第9题'in t and all(v in t.split('9.现有一段旧围墙')[1]for v in ['A.','B.','C.','D.'])
 with pdfplumber.open(Q/'before-wps.pdf')as before:
  oldp=before.pages[1];gaps['before_15_to_16_mm']=(oldp.search('在平面直')[0]['top']-oldp.search('取值范围是')[0]['bottom'])*25.4/72
native_pages={}
for name,path,expected in [('catalog',Q/'service-exports/catalog-pdf.pdf',5),('basket',Q/'service-exports/basket-pdf.pdf',1),('choice',Q/'choice-case/service-exports/choice-pdf.pdf',1)]:
 with pdfplumber.open(path)as d:assert len(d.pages)==expected;native_pages[name]=len(d.pages)
choice=doc(Q/'choice-case/service-exports/choice-docx.docx')
p=next(p for p in choice['xml'].xpath('//w:p',namespaces=ns)if ''.join(p.xpath('.//w:t/text()',namespaces=ns)).startswith('4.'))
assert p.find('w:pPr/w:spacing',ns).get('{'+ns['w']+'}before')=='0'
with pdfplumber.open(Q/'choice-case/wps/choice-docx.pdf')as d:assert len(d.pages)==1
result={'status':'passed in inspected scope','protected_tables':len(tables(Q/'baseline.sqlite3')),'protected_files':len(protected),'source_questions':len(load(Q/'paper-before.json')),'word_text_formula_sizes_media_styles_answer_lines_unchanged':True,'word_answer_lines':new['answer_lines'],'wps_spacing':gaps,'wps_pages':5,'native_pages':native_pages,'choice_fixture_normal_basket_export':True,'q9_complete_on_first_page':True,'scope':'WPS and native PDF; Microsoft Word not tested. Choice fixture lives only in its disposable SQLite copy.'}
(Q/'verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf-8');print(json.dumps(result,ensure_ascii=False,indent=2))
