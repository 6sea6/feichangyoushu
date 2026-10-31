"""Acceptance audit: immutable inputs, package update and actual render metrics."""
from pathlib import Path
from zipfile import ZipFile
from lxml import etree
from pypdf import PdfReader
import copy, hashlib, json, re, sys
import pdfplumber

sys.stdout.reconfigure(encoding='utf-8',errors='backslashreplace')
ROOT=Path(__file__).resolve().parents[2];QA=Path(__file__).resolve().parent
protected=json.loads((QA/'protected-sha256.json').read_text('utf-8'))
for path,sha in protected.items():assert hashlib.sha256(Path(path).read_bytes()).hexdigest()==sha,path
before=json.loads((QA/'source-before.json').read_text('utf-8'))
after=json.loads((ROOT/'制作/测试-20261030/manifest.json').read_text('utf-8-sig'))
def questions(m):return {q['source_key']:q for c in m['chapters'] for l in c['lessons'] for s in l['sections'] for q in s['questions']}
old,new=questions(before),questions(after);assert old.keys()==new.keys()
changed=[key for key in old if old[key]!=new[key]]
for key in old:
    a,b=old[key],new[key];assert a['id']==b['id'] and a['number']==b['number']
    for page,previous in zip(b['pages'],a['pages']):assert {k:v for k,v in page.items() if k!='html'}=={k:v for k,v in previous.items() if k!='html'}

package=ROOT/'题库数据包/七年级第二学期测试-7份175题-v6.zip'
with ZipFile(ROOT/'题库数据包/七年级第二学期测试-7份175题-v5.zip') as a,ZipFile(package) as b,ZipFile(QA/'roundtrip.zip') as c:
    old_m=json.loads(a.read('manifest.json'));new_m=json.loads(b.read('manifest.json'));round_m=json.loads(c.read('manifest.json'))
    source_keys={q['source_key'] for q in new_m['questions']};assert len(source_keys)==175
    assert source_keys=={q['source_key'] for q in old_m['questions']}=={q['source_key'] for q in round_m['questions']}
    for group in ['assets','originals']:
        old_files={x['file'] for x in old_m[group]};new_files={x['file'] for x in new_m[group]};assert old_files==new_files
        for file in old_files:assert a.read(file)==b.read(file)==c.read(file),file
    def hints(m):return {q['source_key']:q.get('print_layout') for q in m['questions']}
    assert hints(new_m)==hints(round_m)

report={'source_questions':len(new),'changed_questions':len(changed),'unchanged_questions':len(new)-len(changed),'protected_files_unchanged':len(protected),'approved_assets_unchanged':len(new_m['assets']),'original_pdfs_unchanged':len(new_m['originals']),'stable_identities_and_roundtrip_hints':True,'renders':{},'table_measurements_mm':{}}
for folder in ['before','word-before','verified','word-verified']:
    report['renders'][folder]={}
    for pdf in sorted((QA/folder).glob('*.pdf')):
        r=PdfReader(pdf)
        empty=[i+1 for i,p in enumerate(r.pages) if len(re.sub(r'[\s\d]','',p.extract_text()))==0]
        report['renders'][folder][pdf.stem]={'pages':len(r.pages),'footer_only_pages':empty}
        if folder in ['verified','word-verified']:assert not empty,str(pdf)
for folder in ['before','word-before','verified','word-verified']:
    pdf=QA/folder/'第14周周末作业.pdf'
    with pdfplumber.open(pdf) as r:
        found=[]
        for i,page in enumerate(r.pages):
            for t in page.find_tables():
                text=str(t.extract())
                if '分数段' in text:
                    x0,y0,x1,y1=t.bbox;found.append({'page':i+1,'width':round((x1-x0)*25.4/72,1),'height':round((y1-y0)*25.4/72,1)})
        report['table_measurements_mm'][folder]=found
update=json.loads((QA/'import-after.json').read_text('utf-8-sig'));repeat=json.loads((QA/'repeat-import.json').read_text('utf-8-sig'))
assert update['new']==0 and update['updated']==len(changed) and repeat['new']==repeat['updated']==0
report['upgrade']={k:update[k] for k in ['new','updated','kept_local']};report['repeat_import']={k:repeat[k] for k in ['new','updated','kept_local']}
(QA/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8')
print(json.dumps(report,ensure_ascii=False))
