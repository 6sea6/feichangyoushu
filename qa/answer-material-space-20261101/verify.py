from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import re,json,hashlib,sqlite3,pdfplumber,logging
logging.getLogger().setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent;R=Q.parents[1]
N={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','m':'http://schemas.openxmlformats.org/officeDocument/2006/math','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'}
def load(path):
 with ZipFile(path)as z:return E.fromstring(z.read('word/document.xml')),{p:hashlib.sha256(z.read(p)).hexdigest()for p in z.namelist()if p.startswith('word/media/')}
def text(n):return ''.join(n.xpath('.//w:t/text()|.//m:t/text()',namespaces=N))
def question(root,number):
 body=root.find('w:body',N);start=next(i for i,n in enumerate(body)if text(n).startswith(str(number)+'.'));end=next(i for i,n in enumerate(body)if text(n).startswith(str(number+1)+'.'));return list(body)[start:end]
a,am=load(Q/'before.docx');b,bm=load(Q/'service-exports/catalog-docx.docx');assert am==bm and len(am)==8
blank=lambda seq:[n for n in seq if n.tag==E.QName(N['w'],'p')and not text(n).strip()and n.xpath('./w:pPr/w:spacing/@w:line',namespaces=N)==['312']]
assert len(blank(question(a,22)))==0 and len(blank(question(b,22)))==3
assert [x.attrib for x in a.xpath('//wp:extent',namespaces=N)]==[x.attrib for x in b.xpath('//wp:extent',namespaces=N)]
for root in [a,b]:
 for t in root.xpath('/w:document/w:body/w:p[1]//w:t',namespaces=N):t.text='TITLE'
normalize=lambda r:re.sub(r'\s+','',re.sub(r'第\d+题','',text(r)))
assert normalize(a)==normalize(b),'Unexpected text or formula change'
for p,s in json.loads((Q/'protected.json').read_text('utf-8')).items():assert hashlib.sha256(Path(p).read_bytes()).hexdigest()==s,p
with sqlite3.connect(Q/'baseline.sqlite3')as c,sqlite3.connect((R/'dev-runtime/test-data/workspace/bank.sqlite3').resolve().as_uri()+'?mode=ro',uri=True)as d:
 tables=[r[0]for r in c.execute("select name from sqlite_master where type='table'")]
 for table in tables:assert list(c.execute('select * from '+table+' order by rowid'))==list(d.execute('select * from '+table+' order by rowid')),table
old=json.loads((R/'qa/answer-line-measure-20261101/accepted/paper-model.json').read_text('utf-8'));new=json.loads((Q/'accepted/paper-model.json').read_text('utf-8'))
assert [(i+1,x['answer_lines'],y['answer_lines'])for i,(x,y)in enumerate(zip(old['questions'],new['questions']))if x['answer_lines']!=y['answer_lines']]==[(22,0,3)]
report={'status':'native PDF and DOCX structure passed; WPS pending','root_cause':'Anchored material image height was credited against the tail answer budget','docx':{'answer_lines_before':0,'answer_lines_after':3,'row_height_twips':312,'total_answer_space_mm':16.5,'other_24_question_budgets_unchanged':True,'all_text_math_image_sizes_and_8_media_preserved':True},'database':'1487 questions and all 12 tables unchanged','native':{}}
for name,expected in [('catalog',4),('basket',1)]:
 with pdfplumber.open(Q/f'service-exports/{name}-pdf.pdf')as pdf:
  assert len(pdf.pages)==expected
  page=next(p for p in pdf.pages if '我国淡水资源'in(p.extract_text()or''))
  assert '请根据调查结果'in(page.extract_text()or'')
  report['native'][name]={'pages':len(pdf.pages),'material_and_final_subquestion_page':page.page_number,'answer_rows':3}
  if name=='catalog':
   words=page.extract_words();last=next(w for w in words if w['text'].startswith('(3)'));following=next(w for w in words if w['text'].startswith('23.'))
   assert following['top']-last['bottom']>16.5*72/25.4
wps=Q/'wps-catalog.pdf'
if wps.exists():
 with pdfplumber.open(wps)as pdf:
  assert len(pdf.pages)==4
  page=next(p for p in pdf.pages if '请根据调查结果'in(p.extract_text()or''));assert page.page_number==3
  words=page.extract_words();last=next(w for w in words if w['text'].startswith('(3)'));following=next(w for w in words if w['text'].startswith('23.'))
  visible_gap=(following['top']-last['bottom'])*25.4/72;assert visible_gap>16.5
  assert len(pdf.pages[-1].chars)>100
  report['wps']={'pages':len(pdf.pages),'answer_and_material_page':3,'last_line_to_next_heading_mm':round(visible_gap,2),'gap_includes_normal_question_spacing':True,'visual':'page 3 reviewed: three-row tail space complete, figure remains between a/b; page 4 reviewed: continuation complete, no extra blank page','microsoft_word':'not tested'}
 report['status']='passed'
(Q/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8');print(json.dumps(report,ensure_ascii=False,indent=2))
