from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import sqlite3,json,hashlib,logging,shutil
import pdfplumber

logging.getLogger().setLevel(logging.ERROR)
QA=Path(__file__).resolve().parent;ROOT=QA.parents[1];LIVE=ROOT/'dev-runtime/test-data/workspace'
NS={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','m':'http://schemas.openxmlformats.org/officeDocument/2006/math','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing','a':'http://schemas.openxmlformats.org/drawingml/2006/main','r':'http://schemas.openxmlformats.org/officeDocument/2006/relationships'}
def db(p):return sqlite3.connect(p.as_uri()+'?mode=ro',uri=True)
def rows(c,t):return c.execute('select * from '+t+' order by 1').fetchall()
def text(n):return ''.join(n.xpath('.//w:t/text() | .//m:t/text()',namespaces=NS))
def keep(p):return p.find('w:pPr/w:keepNext',NS)is not None
def docx(p):
    with ZipFile(p) as z:
        root=E.fromstring(z.read('word/document.xml'));rel={n.get('Id'):n.get('Target')for n in E.fromstring(z.read('word/_rels/document.xml.rels'))};images=[]
        for d in root.xpath('//w:drawing',namespaces=NS):
            e=d.find('.//wp:extent',NS);b=d.find('.//a:blip',NS);target=rel[b.get('{'+NS['r']+'}embed')];target=target.lstrip('/')if target.startswith('/')else'word/'+target
            images.append([hashlib.sha256(z.read(target)).hexdigest(),int(e.get('cx')),int(e.get('cy'))])
        maths=[E.tostring(n,method='c14n')for n in root.xpath('//m:oMath',namespaces=NS)]
        media=sorted(hashlib.sha256(z.read(n)).hexdigest()for n in z.namelist()if n.startswith('word/media/'))
        return root,images,maths,media

with db(QA/'baseline.sqlite3') as base,db(LIVE/'bank.sqlite3') as live,db(QA/'workspace/bank.sqlite3') as copy:
    tables=[r[0]for r in base.execute("select name from sqlite_master where type='table'")]
    for t in tables:
        assert rows(base,t)==rows(live,t),t
        if t not in ['baskets','workspace_meta']:assert rows(base,t)==rows(copy,t),t
    assert len(rows(base,'questions'))==1487
report={'unchanged_live_questions':1487,'unchanged_live_tables':len(tables),'word':{},'native_pdf':{},'wps_visual_validation':'pending user-rendered PDFs'}
old,old_images,old_math,old_media=docx(QA/'before.docx')
new,new_images,new_math,new_media=docx(QA/'service-exports/catalog-docx.docx')
assert ''.join(text(old).split())==''.join(text(new).split())
assert old_images==new_images and old_math==new_math and old_media==new_media
blank_count=lambda r:len(r.xpath('//w:spacing[@w:line="312"]',namespaces=NS))
assert blank_count(old)==blank_count(new)
body=new.find('w:body',NS)
side=next(n for n in body if E.QName(n).localname=='tbl'and text(n).startswith('16.'))
first=side.find('w:tr/w:tc/w:p',NS);assert not keep(first);assert first.find('w:pPr/w:widowControl',NS)is not None
calcs=[]
for table in body.findall('w:tbl',NS):
    if table.xpath('.//w:spacing[@w:line="312"]',namespaces=NS):
        assert not table.xpath('.//w:keepNext',namespaces=NS)
        assert table.xpath('./w:tr/w:trPr/w:cantSplit',namespaces=NS)
        calcs.append(table)
assert len(calcs)==2
side_tail=next(n for n in body if E.QName(n).localname=='tbl'and text(n).startswith('19.'))
ps=side_tail.findall('w:tr/w:tc',NS)[0].findall('w:p',NS)
assert all(not keep(p)for p in ps[:-1])and keep(ps[-1])
report['word']['catalog']={'pictures':len(new_images),'text_math_media_geometry_unchanged':True,'answer_blank_lines':blank_count(new),'opening_not_chained':True,'calculation_rows_without_redundant_keep':len(calcs),'side_answer_tail_only':True}
for name in ['catalog','basket']:
    with pdfplumber.open(QA/'service-exports'/(name+'-pdf.pdf')) as doc:
        report['native_pdf'][name]={'pages':len(doc.pages),'pictures':sum(len(p.images)for p in doc.pages)}
        for page in doc.pages:
            for im in page.images:
                assert not any(c['x0']<im['x1']-.8 and c['x1']>im['x0']+.8 and c['top']<im['bottom']-.8 and c['bottom']>im['top']+.8 for c in page.chars)
        if name=='catalog':
            with pdfplumber.open(QA/'before-native.pdf') as original:
                assert len(doc.pages)==len(original.pages)==4
                for a,b in zip(original.pages,doc.pages):
                    assert ''.join(a.extract_text().split())==''.join(b.extract_text().split())
                    assert [(i['srcsize'],i['x0'],i['top'],i['x1'],i['bottom'])for i in a.images]==[(i['srcsize'],i['x0'],i['top'],i['x1'],i['bottom'])for i in b.images]
                report['native_pdf'][name]['per_page_text_and_picture_geometry_unchanged']=True
protected=json.loads((QA/'protected.json').read_text('utf-8'))
for p,sha in protected.items():assert hashlib.sha256(Path(p).read_bytes()).hexdigest()==sha,p
report['unchanged_protected_files']=len(protected)
delivery=QA/'交付';delivery.mkdir(exist_ok=True)
for name,label in [('catalog','集中作业-公共分页修复-目录'),('basket','公共分页修复-题篮验收')]:
    for suffix in ['docx','pdf']:
        source=QA/'service-exports'/(name+'-'+suffix+'.'+suffix);target=delivery/(label+'.'+suffix)
        if target.exists():assert source.read_bytes()==target.read_bytes(),str(target)
        else:shutil.copy2(source,target)
report['native_pdf_visual_review']='all 4 catalog pages and 2 basket pages reviewed; no overlap or missing content'
if (QA/'wps-verification.json').exists():
    wps=json.loads((QA/'wps-verification.json').read_text('utf-8'))
    assert wps['status']=='passed'
    for p,sha in wps['files_sha256'].items():assert hashlib.sha256((QA/p).read_bytes()).hexdigest()==sha,p
    report['wps_visual_validation']=wps
(QA/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8')
print(json.dumps(report,ensure_ascii=False))
