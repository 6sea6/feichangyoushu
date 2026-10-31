from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import sqlite3,json,re,hashlib,copy,shutil

QA=Path(__file__).resolve().parent;ROOT=QA.parents[1]
def database(path):return sqlite3.connect(path.as_uri()+'?mode=ro',uri=True)
base=database(QA/'baseline.sqlite3');live=database(ROOT/'dev-runtime/test-data/workspace/bank.sqlite3')
old=dict(base.execute('select id,payload from questions'));new=dict(live.execute('select id,payload from questions'))
assert len(old)==len(new)==1487
changed={i for i in old if old[i]!=new[i]};assert changed=={1390,1395,1408,1443}
def markup(q):return ''.join(p['html'] for p in q['pages'])
def math_signature(html):
    root=E.HTML(html)
    def clean(n):
        for k in list(n.attrib):
            if k=='xmlns' or k.startswith('xmlns:'):del n.attrib[k]
        for c in n:clean(c)
    result=[]
    for n in root.iter('math'):
        n=copy.deepcopy(n);clean(n);result.append(E.tostring(n,method='c14n'))
    return result
def text(html):return ''.join(E.HTML(html).itertext())
details=[]
for id in changed:
    a,b=json.loads(old[id]),json.loads(new[id]);fields={k for k in set(a)|set(b) if a.get(k)!=b.get(k)}
    assert fields<={'pages','stem_html','plain_text','body_edited','revision','updated_at'}
    assert b['revision']==a['revision']+1
    before,after=markup(a),markup(b)
    if id==1390:
        before=re.sub(r'<p\b[^>]*>.*?</p>',lambda m:'' if re.fullmatch(r'(?:第\s*\d+\s*题图\s*)+',text(m[0]).strip()) else m[0],before,flags=re.S)
        assert '第8题图第9题图' not in text(after)
    assert math_signature(before)==math_signature(after),(id,'math changed')
    assert re.findall(r'<img[^>]*src="([^"]+)"',before)==re.findall(r'<img[^>]*src="([^"]+)"',after)
    if id in (1395,1443):assert re.sub(r'\s','',text(before))==re.sub(r'\s','',text(after))
    details.append({'id':id,'source_key':a['source_key'],'changed_fields':sorted(fields),'math_and_assets_preserved':True})
for table in ['baskets','snapshots','mistakes','jobs','settings','datasets','question_knowledge','question_methods']:
    assert base.execute('select * from '+table+' order by 1').fetchall()==live.execute('select * from '+table+' order by 1').fetchall(),table
assert '第8题图' not in live.execute('select search_text from question_index where question_id=1390').fetchone()[0]
search=live.execute('select search_text from question_index where question_id=1408').fetchone()[0];assert '地点' in search and '时间' in search
protected=json.loads((QA/'protected.json').read_text('utf-8'))
for path,sha in protected.items():assert hashlib.sha256(Path(path).read_bytes()).hexdigest()==sha,path
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','m':'http://schemas.openxmlformats.org/officeDocument/2006/math','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'}
outputs=json.loads((QA/'output-inspection.json').read_text('utf-8'))
asset=json.loads(new[1359])['course_layout'][0]['figures'][0]['src'];raw=(ROOT/'dev-runtime/test-data/workspace'/asset.lstrip('/')).read_bytes()
for name in ['catalog-composite-docx.docx','basket-docx.docx']:
    with ZipFile(QA/'service-exports'/name) as z:
        media=[z.read(n) for n in z.namelist() if n.startswith('word/media/')];assert raw in media
    assert any(w==88. for w,h in outputs[name]['images_mm'])
for name in ['catalog-text-docx.docx','catalog-bracket-docx.docx','basket-docx.docx']:
    with ZipFile(QA/'service-exports'/name) as z:
        x=E.fromstring(z.read('word/document.xml'))
        for p in x.findall('.//w:p',ns):
            s=''.join(p.xpath('.//w:t/text()|.//m:t/text()',namespaces=ns));assert not re.fullmatch(r'\s*[（(][\s▲]*[）)]\s*',s),s
        if 'bracket' not in name:
            assert '地点（座位数）/时间' in outputs[name]['text']
            assert '第8题图第9题图' not in outputs[name]['text']
for name in ['catalog-composite-pdf.pdf','basket-pdf.pdf']:
    assert any(abs(im['width_mm']-88)<.5 for im in outputs[name]['images'])
for name,item in outputs.items():
    if name.endswith('.pdf'):assert all(len(re.sub(r'[\s\d]','',p))>0 for p in item['text'])
def failure(path,key):return re.search(r'^[ \t]+'+key+r': (.*)$',path.read_text('utf-8'),re.M)[1]
assert failure(QA/'classroom-baseline.log','left')==failure(QA/'render-tests.log','left')
assert failure(QA/'classroom-baseline.log','right')==failure(QA/'render-tests.log','right')
report={'live_updated':details,'other_questions_unchanged':1483,'protected_files_unchanged':len(protected),'personal_records_and_review_preserved':True,'search_projection_updated':True,'idempotence':json.loads((QA/'live-repeat.json').read_text()),'exports':{k:{kk:vv for kk,vv in v.items() if kk!='text'} for k,v in outputs.items()},'word_visual_rendered':False,'existing_classroom_snapshot_failure_reproduced_before_change':True,'build_sha256':hashlib.sha256((ROOT/'dev-runtime/feichang-math.exe').read_bytes()).hexdigest()}
(QA/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8')
delivery=QA/'交付';delivery.mkdir(exist_ok=True)
for source,target in [('catalog-composite-pdf.pdf','组合图修复.pdf'),('catalog-composite-docx.docx','组合图修复.docx'),('catalog-text-pdf.pdf','正文与表头修复.pdf'),('catalog-text-docx.docx','正文与表头修复.docx'),('basket-pdf.pdf','题篮综合验收.pdf')]:shutil.copy2(QA/'service-exports'/source,delivery/target)
print(json.dumps({'updated':len(changed),'unchanged':1483,'protected_files':len(protected),'composite_width_mm':88,'idempotence':report['idempotence'],'preexisting_classroom_failure_confirmed':True,'build_sha256':report['build_sha256']},ensure_ascii=False))
