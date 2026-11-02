from pathlib import Path
from collections import Counter
from hashlib import sha256
from lxml import etree as E
import json, sqlite3, zipfile, re, difflib
import pdfplumber

Q=Path(__file__).resolve().parent
R=Q.parents[1]
def load(p): return json.loads(p.read_text('utf-8'))
def digest(b): return sha256(b).hexdigest()
def database(p):
    with sqlite3.connect(p.resolve().as_uri()+'?mode=ro',uri=True) as db:
        return {n: sorted(map(repr,db.execute('SELECT * FROM "'+n.replace('"','""')+'"')))
                for n, in db.execute("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")}
before=database(Q/'baseline.sqlite3')
after=database(R/'dev-runtime/test-data/workspace/bank.sqlite3')
assert before==after, 'Protected workspace changed'
protected=load(Q/'protected.json')
for path,expected in protected.items(): assert digest(Path(path).read_bytes())==expected,path
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main',
    'm':'http://schemas.openxmlformats.org/officeDocument/2006/math',
    'a':'http://schemas.openxmlformats.org/drawingml/2006/main',
    'wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing',
    'r':'http://schemas.openxmlformats.org/officeDocument/2006/relationships'}
def word(path):
    with zipfile.ZipFile(path) as z:
        root=E.fromstring(z.read('word/document.xml'))
        rel={r.get('Id'):r.get('Target') for r in E.fromstring(z.read('word/_rels/document.xml.rels'))}
        pictures=[]
        for d in root.xpath('//wp:inline|//wp:anchor',namespaces=ns):
            e=d.find('wp:extent',ns); rid=d.find('.//a:blip',ns).get('{'+ns['r']+'}embed')
            media=z.read('word/'+rel[rid])
            pictures.append((digest(media),int(e.get('cx')),int(e.get('cy'))))
        captions=[]
        for p in root.xpath('//w:p',namespaces=ns):
            text=''.join(p.xpath('.//w:t/text()',namespaces=ns))
            if re.fullmatch(r'第\s*\d+\s*题',text) and p.xpath('./w:pPr/w:jc[@w:val="center"]',namespaces=ns):
                captions.append(text);p.getparent().remove(p)
        # Titles intentionally differ; all remaining body text must be retained.
        title=root.find('w:body/w:p',ns);title.getparent().remove(title)
        text=''.join(root.xpath('//w:t/text()',namespaces=ns))
        math=[E.tostring(m,method='c14n') for m in root.xpath('//m:oMath',namespaces=ns)]
        media=Counter(digest(z.read(p)) for p in z.namelist() if p.startswith('word/media/'))
        return {'text':re.sub(r'\s','',text),'math':Counter(math),'pictures':Counter(pictures),
                'media':media,'captions':Counter(captions)}
old=word(Q/'before.docx');new=word(Q/'service-exports/catalog-docx.docx')
for key in ['text','math','pictures','media','captions']:
    if old[key]!=new[key]:
        if key=='text': print('TEXT DIFF',list(difflib.ndiff([old[key]],[new[key]])))
        else: print('DIFF',key,old[key]-new[key],new[key]-old[key])
    assert old[key]==new[key], key
report=load(Q/'service-exports/report.json')
assert not report['visible_windows_created']
exports=report['exports']
assert exports[0]['page_fit']==exports[1]['page_fit'],'Catalog formats disagree'
assert exports[2]['page_fit']==exports[3]['page_fit'],'Basket formats disagree'
native={}
for name in ['catalog-pdf','basket-pdf']:
    with pdfplumber.open(Q/'service-exports'/f'{name}.pdf') as pdf:
        native[name]={'pages':len(pdf.pages),'text_by_page':[p.extract_text() for p in pdf.pages]}
assert '第8题' in native['catalog-pdf']['text_by_page'][0]
assert '第9题' in native['catalog-pdf']['text_by_page'][0]
models={}
for name in ['paper','boundary']:
    model=load(Q/'accepted'/f'{name}-model.json')
    models[name]={'answer_lines':[q['answer_lines'] for q in model['questions']],
                  'short_flows':[{k:v for k,v in f.items() if k not in ['table','prefix','suffix']} for f in model.get('short_flows',[])]}
initial_model=load(Q/'initial-accepted/paper-model.json')
assert models['paper']['answer_lines']==[q['answer_lines']for q in initial_model['questions']]
result={'protected_tables':{n:len(rows) for n,rows in before.items()},
        'protected_files':len(protected),'word_content_math_media_sizes_equal':True,
        'word_figures':sum(new['pictures'].values()),'word_media':len(new['media']),
        'native_pdf':native,'models':models,
        'wps_visual_validation':'pending user conversion'}
(Q/'verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf-8')
print(json.dumps({k:v for k,v in result.items() if k not in ['native_pdf','models']},ensure_ascii=False))
print('Native pages:',{k:v['pages'] for k,v in native.items()})
