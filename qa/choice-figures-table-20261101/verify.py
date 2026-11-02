from pathlib import Path
from zipfile import ZipFile
from collections import Counter
from lxml import etree as E
from PIL import Image
import json,sqlite3,hashlib,logging,pdfplumber
logging.getLogger().setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent;ROOT=Q.parents[1];N={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','m':'http://schemas.openxmlformats.org/officeDocument/2006/math','a':'http://schemas.openxmlformats.org/drawingml/2006/main','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing','r':'http://schemas.openxmlformats.org/officeDocument/2006/relationships'}
def figures(x):
 if isinstance(x,dict):
  if x.get('kind')=='figure':yield x['value']
  for v in x.values():yield from figures(v)
 elif isinstance(x,list):
  for v in x:yield from figures(v)
model=json.loads((Q/'accepted/paper-model.json').read_text('utf-8'));group=list(figures(model['questions'][3]));chart=list(figures(model['questions'][20]));assert len(group)==4 and len(chart)==1
prefixes=['8e7495','e4b86f','7e57ff','4e8be1'];scales=[]
for f,prefix in zip(group,prefixes):
 p=next((Q/'assets').glob(prefix+'*'));im=Image.open(p);assert abs(f['width_mm']/f['height_mm']-im.width/im.height)<1e-5;scales.append(f['width_mm']/im.width)
assert max(scales)-min(scales)<1e-7 and max(f['width_mm']for f in group)<=39.75
assert chart[0]['width_mm']>40 and chart[0]['height_mm']<=55
boundaries=json.loads((Q/'accepted/boundaries-model.json').read_text('utf-8'))['questions'];assert [list(figures(x))for x in boundaries[:3]]==[group]*3
assert list(figures(boundaries[-1]))[0]['width_mm']==30

def word(path):
 with ZipFile(path)as z:
  r=E.fromstring(z.read('word/document.xml'));media={p:hashlib.sha256(z.read(p)).hexdigest()for p in z.namelist()if p.startswith('word/media/')};return r,media
old,oldmedia=word(Q/'before.docx');new,newmedia=word(Q/'service-exports/catalog-docx.docx');assert oldmedia==newmedia and len(newmedia)==12
fonts=[]
for node in new.xpath('//m:t|//w:t',namespaces=N):
 if node.text and any('①'<=c<='⑳'for c in node.text):
  r=node.getparent();fonts.extend(r.xpath('./w:rPr/w:rFonts/@w:ascii',namespaces=N))
  for style in r.xpath('./m:rPr/m:sty',namespaces=N):assert style.get('{'+N['m']+'}val')=='p'
assert set(fonts)=={'Noto Serif SC'}
# Preserve formula text and structure; only font selection and pure-numbered
# label upright style are allowed differences in the OMML trees.
def math(root):
 out=[]
 for node in root.xpath('//m:oMath',namespaces=N):
  node=E.fromstring(E.tostring(node))
  for f in node.xpath('.//w:rFonts',namespaces=N):f.getparent().remove(f)
  for r in node.xpath('.//m:r',namespaces=N):
   text=''.join(r.xpath('./m:t/text()',namespaces=N))
   if text and all('①'<=c<='⑳'for c in text):
    for style in r.xpath('./m:rPr/m:sty',namespaces=N):style.set('{'+N['m']+'}val','p')
  out.append(E.tostring(node,method='c14n'))
 return out
assert math(old)==math(new)
# Exactly two upright label corrections after the first WPS review; the
# focused document is byte-equivalent at document.xml level.
a,_=word(Q/'first-service-exports/basket-docx.docx');b,_=word(Q/'service-exports/basket-docx.docx');assert E.tostring(a,method='c14n')==E.tostring(b,method='c14n')
a,_=word(Q/'first-service-exports/catalog-docx.docx');styles=0
for r in a.xpath('//m:r',namespaces=N):
 text=''.join(r.xpath('./m:t/text()',namespaces=N))
 if text and all('①'<=c<='⑳'for c in text):
  for style in r.xpath('./m:rPr/m:sty',namespaces=N):
   if style.get('{'+N['m']+'}val')=='i':styles+=1;style.set('{'+N['m']+'}val','p')
assert styles==2 and E.tostring(a,method='c14n')==E.tostring(new,method='c14n')

native={};circles=[]
for name,expected in [('catalog',4),('basket',1),('boundaries',1)]:
 with pdfplumber.open(Q/f'service-exports/{name}-pdf.pdf')as pdf:
  assert len(pdf.pages)==expected;native[name]={'pages':len(pdf.pages)}
  if name!='boundaries':
   glyphs=[c for p in pdf.pages for c in p.chars if len(c['text'])==1 and'①'<=c['text']<='⑳'];assert len({c['fontname']for c in glyphs})==1 and max(c['width']for c in glyphs)-min(c['width']for c in glyphs)<.01
   if name=='catalog':circles=glyphs
  # Test chart/table vertical centers from actual vector geometry.
  page=next(p for p in pdf.pages if '组别' in p.extract_text());table=next(t for t in page.find_tables()if len(t.rows)==6);box=table.bbox
  image=min((i for i in page.images if i['x0']>box[2]),key=lambda i:abs((i['top']+i['bottom']-box[1]-box[3])/2))
  delta=(image['top']+image['bottom']-box[1]-box[3])/2;assert abs(delta)<2,(name,delta)
  native[name]['table_figure_center_delta_mm']=delta*25.4/72
  if name=='catalog':assert abs(image['width']*25.4/72-chart[0]['width_mm'])<0.25
assert circles and all('NotoSerifSC-Regular' in c['fontname']for c in circles)

def records(path):
 with sqlite3.connect(path.resolve().as_uri()+'?mode=ro',uri=True)as c:return dict(c.execute('select id,payload from questions order by id'))
base=records(Q/'baseline.sqlite3');assert len(base)==1487 and base==records(ROOT/'dev-runtime/test-data/workspace/bank.sqlite3');qa=records(Q/'workspace/bank.sqlite3');assert all(qa[k]==v for k,v in base.items())
protected=json.loads((Q/'protected.json').read_text('utf-8'))
for p,sha in protected.items():assert hashlib.sha256(Path(p).read_bytes()).hexdigest()==sha,p
wps=[]
for name in ['catalog','basket']:
 with pdfplumber.open(Q/f'wps-{name}.pdf')as p:wps.append({'name':name,'pages':len(p.pages),'page_rasterized':all(not page.chars and len(page.images)==1 for page in p.pages)})
assert [x['pages']for x in wps]==[4,1]
report={'status':'primary-feedback-passed','native':native,'option_sizes_mm':[{k:v for k,v in f.items()if k!='png'}for f in group],'common_option_mm_per_pixel':scales,'chart_size_mm':[{k:v for k,v in f.items()if k!='png'}for f in chart],'circle_font':'Noto Serif SC','docx_media_unchanged':len(newmedia),'math_structure_and_text_unchanged':True,'question_records_unchanged':len(base),'protected_files':len(protected),'wps_first_review':wps,'focused_word_unchanged_after_wps':True,'supplemental_upright_changes':styles,'supplemental_wps':'not repeated; request withdrawn; only two upright properties changed','backend_build_log':'development-build.log'}
(Q/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8');print(json.dumps({k:v for k,v in report.items()if k not in ['option_sizes_mm','common_option_mm_per_pixel','chart_size_mm']},ensure_ascii=False,indent=2))
