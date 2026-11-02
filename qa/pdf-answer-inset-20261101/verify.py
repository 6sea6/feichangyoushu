from pathlib import Path
from zipfile import ZipFile
from collections import Counter
from lxml import etree as E
import sqlite3,json,hashlib,logging,pdfplumber
logging.getLogger().setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent;ROOT=Q.parents[1];OUT=Q/'service-exports'
N={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main'}

def pdf_fields(path,minimum_x=350):
 result=[]
 with pdfplumber.open(path)as pdf:
  for n,p in enumerate(pdf.pages):
   fields=sorted([c for c in p.chars if c['text']==')' and c['x0']>minimum_x and any(o['text']=='(' and abs(o['top']-c['top'])<0.1 and abs(c['x0']-o['x1']-2*c['size'])<0.1 for o in p.chars)],key=lambda c:c['top'])
   for c in fields:result.append({'page':n+1,'right_pt':c['x1'],'top_pt':c['top'],'font_pt':c['size'],'inset_pt':p.width-17.5*72/25.4-c['x1']})
  return len(pdf.pages),result

pages,fields=pdf_fields(OUT/'catalog-pdf.pdf');assert pages==4 and len(fields)==10,(pages,fields)
normal=[f for f in fields if f['right_pt']>500]
assert len(normal)==9 and max(f['right_pt']for f in normal)-min(f['right_pt']for f in normal)<0.03
for f in normal:assert abs(f['inset_pt']-2*f['font_pt'])<0.25,f
# The seventh field uses its own 138 mm text column, alongside a diagram.
narrow=next(f for f in fields if f['right_pt']<500)
assert abs((17.5+138)*72/25.4-narrow['right_pt']-2*narrow['font_pt'])<0.5
before_pages,before=pdf_fields(Q/'before.pdf');assert before_pages==pages
assert before[4]['right_pt']-normal[4]['right_pt']>20
# Keep the original math baseline relationship (Latin and Chinese fonts differ).
with pdfplumber.open(OUT/'catalog-pdf.pdf')as pdf:
 p=pdf.pages[0];end=next(c for c in p.chars if c['text']=='是'and 430<c['top']<450)
 assert abs(fields[4]['top_pt']-end['top']-0.54)<0.1

manifest=json.loads((Q/'fixtures.json').read_text('utf-8'));boundaries=[]
with pdfplumber.open(OUT/'boundary-pdf.pdf')as pdf:
 for page_num,p in enumerate(pdf.pages,1):
  starts=sorted([c for c in p.chars if c['text']=='('],key=lambda c:c['top']);ends=sorted([c for c in p.chars if c['text']==')'],key=lambda c:c['top']);tails=sorted([c for c in p.chars if c['text']=='终'],key=lambda c:c['top'])
  assert len(starts)==len(ends)==len(tails)
  for left,right,tail in zip(starts,ends,tails):
   case=manifest[len(boundaries)];inset=p.width-17.5*72/25.4-right['x1'];gap=left['x0']-tail['x1'];dy=left['top']-tail['top']
   if case['expected']=='inline':assert abs(gap)<0.05 and abs(dy)<1.0,(case,gap,dy)
   else:assert abs(inset-2*right['size'])<0.25,(case,inset)
   if 'wrap' in case['name']:assert dy>10,(case,dy)
   boundaries.append(dict(case,page=page_num,inset_pt=inset,text_gap_pt=gap,vertical_delta_pt=dy))
 assert len(boundaries)==9 and len(pdf.pages)==2 and boundaries[-1]['page']==2
 assert abs(boundaries[6]['inset_pt']-boundaries[7]['inset_pt'])<0.01

basket_pages,basket=pdf_fields(OUT/'basket-pdf.pdf');assert basket_pages==1 and len(basket)==2
for f in basket:assert abs(f['inset_pt']-2*f['font_pt'])<0.25
with pdfplumber.open(OUT/'basket-pdf.pdf')as pdf:assert sum(c['text']=='▲'for p in pdf.pages for c in p.chars)==2

def word(path):
 with ZipFile(path)as z:
  r=E.fromstring(z.read('word/document.xml'))
  for t in r.xpath('/w:document/w:body/w:p[1]//w:t',namespaces=N):t.text='TITLE'
  media={n:hashlib.sha256(z.read(n)).hexdigest()for n in z.namelist()if n.startswith('word/media/')}
  return E.tostring(r,method='c14n'),media
old,old_media=word(Q/'before.docx');new,new_media=word(OUT/'catalog-docx.docx');assert old==new and old_media==new_media
# Glyph inventory, including all mathematical expressions, is unchanged.
def glyphs(path):
 with pdfplumber.open(path)as p:return Counter(c['text']for i,page in enumerate(p.pages)for c in page.chars if c['top']<810 and(i>0 or c['top']>95))
assert glyphs(Q/'before.pdf')==glyphs(OUT/'catalog-pdf.pdf')

def rows(path):
 with sqlite3.connect(path.resolve().as_uri()+'?mode=ro',uri=True)as c:return c.execute('select id,payload from questions order by id').fetchall()
base=rows(Q/'baseline.sqlite3');assert len(base)==1487 and base==rows(Q/'workspace/bank.sqlite3')==rows(ROOT/'dev-runtime/test-data/workspace/bank.sqlite3')
protected=json.loads((Q/'protected.json').read_text('utf-8'))
for p,sha in protected.items():assert hashlib.sha256(Path(p).read_bytes()).hexdigest()==sha,p
report={'status':'passed','native_pdf_pages':{'catalog':pages,'boundary':2,'basket':basket_pages},'catalog_fields':fields,'before_q5_right_pt':before[4]['right_pt'],'after_q5_right_pt':fields[4]['right_pt'],'boundaries':boundaries,'question_records_unchanged':len(base),'protected_files':len(protected),'docx_body_except_title_identical':True,'docx_media_identical':len(new_media),'pdf_glyph_inventory_unchanged':True,'word_rendering':'No Word layout change; DOCX content/style/dimensions/media unchanged. No new WPS render, no desktop operations.'}
(Q/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8');print(json.dumps({k:v for k,v in report.items()if k not in ['boundaries','catalog_fields']},ensure_ascii=False,indent=2))
