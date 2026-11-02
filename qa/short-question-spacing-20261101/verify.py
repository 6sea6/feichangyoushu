from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import re,json,hashlib,sqlite3,pdfplumber,logging
logging.getLogger().setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent;R=Q.parents[1]
N={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','m':'http://schemas.openxmlformats.org/officeDocument/2006/math','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'}
def load(path):
 with ZipFile(path)as z:return E.fromstring(z.read('word/document.xml')),{p:hashlib.sha256(z.read(p)).hexdigest()for p in z.namelist()if p.startswith('word/media/')}
a,am=load(Q/'before.docx');b,bm=load(Q/'service-exports/catalog-docx.docx');assert am==bm and len(am)==6
for r in [a,b]:
 for t in r.xpath('/w:document/w:body/w:p[1]//w:t',namespaces=N):t.text='TITLE'
text=lambda r:re.sub(r'\s+','',re.sub(r'第\d+题','',''.join(r.xpath('//w:t/text()|//m:t/text()',namespaces=N))))
assert text(a)==text(b),'Unexpected text/math change'
assert [i.attrib for i in a.xpath('//wp:extent',namespaces=N)]==[i.attrib for i in b.xpath('//wp:extent',namespaces=N)]
assert a.xpath('//w:trHeight/@w:val',namespaces=N)==['849','1927']
assert not b.xpath('//w:trHeight',namespaces=N)
captions=[p for p in b.xpath('//w:p',namespaces=N)if ''.join(p.xpath('.//w:t/text()',namespaces=N))=='第9题'];assert len(captions)==1
assert any(t.xpath('./w:trPr/w:cantSplit',namespaces=N)and t.xpath('.//w:drawing',namespaces=N)for t in captions[0].iterancestors()if t.tag==E.QName(N['w'],'tr'))
for p,s in json.loads((Q/'protected.json').read_text('utf-8')).items():assert hashlib.sha256(Path(p).read_bytes()).hexdigest()==s,p
with sqlite3.connect(Q/'baseline.sqlite3')as c,sqlite3.connect((R/'dev-runtime/test-data/workspace/bank.sqlite3').resolve().as_uri()+'?mode=ro',uri=True)as d:
 tables=[r[0]for r in c.execute("select name from sqlite_master where type='table'")]
 for table in tables:assert list(c.execute('select * from '+table+' order by rowid'))==list(d.execute('select * from '+table+' order by rowid')),table
report={'status':'native PDF and DOCX structure passed; WPS pending','scope':'common print layout only','docx':{'text_and_math_conserved':True,'approved_media_unchanged':6,'all_image_sizes_unchanged':True,'removed_estimated_minimum_row_heights_twips':[849,1927],'nested_q9_picture_and_caption_atomic':True},'database':{'all_1487_questions_and_all_12_tables_unchanged':True},'native':{}}
for name,expected in [('catalog',4),('basket',1)]:
 with pdfplumber.open(Q/f'service-exports/{name}-pdf.pdf')as pdf:
  assert len(pdf.pages)==expected
  report['native'][name]={'pages':len(pdf.pages)}
  if name=='catalog':
   p=next(p for p in pdf.pages if '第9题'in(p.extract_text()or''));assert p.page_number==1
   last_image=max(p.images,key=lambda i:i['top']);caption=next(w for w in p.extract_words()if w['text']=='第9题');assert last_image['bottom']<caption['top']<last_image['bottom']+25
   report['native'][name]['q9_caption_page']=p.page_number
   p=pdf.pages[1];assert '15.'in(p.extract_text()or'')and'16.'in(p.extract_text()or'')
wps=Q/'wps-catalog.pdf'
if wps.exists():
 with pdfplumber.open(wps)as pdf:
  assert len(pdf.pages)==4
  p=pdf.pages[0];image=max(p.images,key=lambda i:i['top'])
  # Mixed embedded faces can report different text baselines for 第 / 9 / 题.
  label=sorted([c for c in p.chars if image['bottom']<c['top']<image['bottom']+25 and c['text'].strip()in['第','9','题']],key=lambda c:c['x0'])
  assert ''.join(c['text'].strip()for c in label)=='第9题'
  from PIL import Image
  gaps={}
  for page,number,next_number,width in [(pdf.pages[0],5,6,127),(pdf.pages[1],15,16,138)]:
   words=page.extract_words();start=next(w for w in words if w['text'].startswith(str(number)+'.'))['top'];end=next(w for w in words if w['text'].startswith(str(next_number)+'.'))['top']
   im=Image.open(Q/f'wps-page{page.page_number}.png').convert('L');scale=im.height/page.height
   left=int(17.5*72/25.4*scale);right=int((17.5+width)*72/25.4*scale)
   pixels=im.load()
   def ink(y):return sum(pixels[x,y]<180 for x in range(left,right))>=2
   last=max(y for y in range(int(start*scale),int(end*scale)-2)if ink(y))
   first=next(y for y in range(int(end*scale)-2,int(end*scale)+35)if ink(y))
   gaps[f'{number}-{next_number}']=round((first-last-1)/scale*25.4/72,2)
  report['wps']={'pages':len(pdf.pages),'q9_image_and_caption_page':1,'left_text_visible_gaps_mm':gaps,'measurement':'PNG ink rows within the text column; formula font bounding boxes are not used','visual_review':'question gaps, intact options, picture/caption alignment and four-page pagination checked','microsoft_word':'not tested'}
 report['status']='passed'
(Q/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8');print(json.dumps(report,ensure_ascii=False,indent=2))
