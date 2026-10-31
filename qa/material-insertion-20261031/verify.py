from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import sqlite3,json,re,copy,hashlib,logging,subprocess,unicodedata,shutil
import pdfplumber
logging.getLogger().setLevel(logging.ERROR)
QA=Path(__file__).resolve().parent;ROOT=QA.parents[1]
def db(path):return sqlite3.connect(path.as_uri()+'?mode=ro',uri=True)
def html(q):return ''.join(p['html'] for p in q['pages'])
def plain(source):return ''.join(E.HTML(source).itertext())
def canonical_math(source):
 result=[]
 for node in E.HTML(source).iter('math'):
  n=copy.deepcopy(node)
  for el in n.iter():
   for k in list(el.attrib):
    if k=='xmlns' or k.startswith('xmlns:'):del el.attrib[k]
  result.append(E.tostring(n,method='c14n'))
 return result
def check_database(path,live=False):
 b=db(QA/'baseline.sqlite3');c=db(path);before=dict(b.execute('select id,payload from questions'));after=dict(c.execute('select id,payload from questions'));assert len(before)==len(after)==1487
 assert [i for i in before if before[i]!=after[i]]==[1359]
 old,new=json.loads(before[1359]),json.loads(after[1359]);fields={k for k in set(old)|set(new) if old.get(k)!=new.get(k)};assert fields<={'pages','stem_html','plain_text','revision','updated_at'};assert new['revision']==old['revision']+1
 assert plain(html(old))==plain(html(new));assert canonical_math(html(old))==canonical_math(html(new));assert re.findall(r'<img[^>]+src="([^"]+)"',html(old))==re.findall(r'<img[^>]+src="([^"]+)"',html(new))
 first=new['pages'][0]['html'];tree=E.HTML(first);groups=tree.xpath('//*[contains(concat(" ",normalize-space(@class)," ")," anchored-figure ")]');assert len(groups)==1;assert groups[0].get('data-figure-id')==old['course_layout'][0]['figures'][0]['id']
 assert first.index('扇形图')<first.index('anchored-figure')<first.index('这一组的是')
 if live:
  for table in ['baskets','snapshots','mistakes','jobs','settings','datasets','question_knowledge','question_methods']:
   assert b.execute('select * from '+table+' order by 1').fetchall()==c.execute('select * from '+table+' order by 1').fetchall(),table
 return {'changed_fields':sorted(fields),'updated':1,'unchanged':1486,'revision_before':old['revision'],'revision_after':new['revision'],'text_math_assets_and_protected_fields_preserved':True}
report={'copy':check_database(QA/'workspace/bank.sqlite3'),'pdf':{},'word':{},'word_visual_rendering':'not performed; no desktop or WPS control'}
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','m':'http://schemas.openxmlformats.org/officeDocument/2006/math','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'}
source=json.loads(db(QA/'baseline.sqlite3').execute('select payload from questions where id=1359').fetchone()[0]);raw=(ROOT/'dev-runtime/test-data/workspace'/source['course_layout'][0]['figures'][0]['src'].lstrip('/')).read_bytes()
for entry in ['catalog','basket']:
 pdf=QA/'service-exports'/(entry+'-pdf.pdf')
 with pdfplumber.open(pdf) as d:
  assert len(d.pages)==1;page=d.pages[0];assert len(page.images)==1;im=page.images[0];lines=page.extract_text_lines();a=[n for n in lines if unicodedata.normalize('NFKC',n['text']).startswith('a.')];b=[n for n in lines if unicodedata.normalize('NFKC',n['text']).startswith('b.')];assert len(a)==len(b)==1
  assert a[0]['bottom']<im['top']<im['bottom']<b[0]['top'];width=(im['x1']-im['x0'])*25.4/72;assert abs(width-88)<.5
  report['pdf'][entry]={'pages':1,'pictures':1,'order':'a -> picture -> b','width_mm':round(width,3),'a_bottom_pt':a[0]['bottom'],'image_top_pt':im['top'],'image_bottom_pt':im['bottom'],'b_top_pt':b[0]['top']}
 subprocess.run(['pdftoppm','-scale-to','1500','-png','-singlefile',str(pdf),str(QA/(entry+'-pdf'))],check=True,capture_output=True)
 with ZipFile(QA/'service-exports'/(entry+'-docx.docx')) as z:
  x=E.fromstring(z.read('word/document.xml'));stream=''
  for node in x.iter():
   if node.tag in ['{'+ns['w']+'}t','{'+ns['m']+'}t']:stream+=node.text or ''
   elif node.tag=='{'+ns['w']+'}drawing':stream+='[PICTURE]'
  assert stream.count('[PICTURE]')==1 and stream.index('a.5月份')<stream.index('[PICTURE]')<stream.index('b.5月份')
  ext=x.findall('.//wp:extent',ns);assert len(ext)==1 and int(ext[0].get('cx'))==3168000
  media=[z.read(n) for n in z.namelist() if n.startswith('word/media/')];assert media==[raw]
  report['word'][entry]={'pictures':1,'order':'a -> picture -> b','width_mm':88,'original_media_bytes_unchanged':True}
base=db(QA/'baseline.sqlite3');conflict=db(QA/'conflict-workspace/bank.sqlite3');assert dict(base.execute('select id,payload from questions'))==dict(conflict.execute('select id,payload from questions'))
assert not (QA/'conflict-must-not-exist.sqlite3').exists() and not (QA/'conflict-must-not-exist.json').exists();report['version_conflict_stopped']=True
protected=json.loads((QA/'protected.json').read_text('utf-8'))
for p,sha in protected.items():assert hashlib.sha256(Path(p).read_bytes()).hexdigest()==sha,p
report['protected_files_unchanged']=len(protected);report['copy_idempotence']=json.loads((QA/'copy-repeat.json').read_text())
if (QA/'live-update.json').exists():
 report['live']=check_database(ROOT/'dev-runtime/test-data/workspace/bank.sqlite3',True);report['live_idempotence']=json.loads((QA/'live-repeat.json').read_text())
(QA/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8')
out=QA/'交付';out.mkdir(exist_ok=True)
for source,target in [('catalog-pdf.pdf','插入位置修复-目录.pdf'),('catalog-docx.docx','插入位置修复-目录.docx'),('basket-pdf.pdf','插入位置修复-题篮.pdf'),('basket-docx.docx','插入位置修复-题篮.docx')]:shutil.copy2(QA/'service-exports'/source,out/target)
print(json.dumps(report,ensure_ascii=False))
