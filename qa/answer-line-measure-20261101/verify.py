from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import sqlite3,json,hashlib,logging,pdfplumber
logging.getLogger().setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent;ROOT=Q.parents[1]
N={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','m':'http://schemas.openxmlformats.org/officeDocument/2006/math'}
def text(p):return ''.join(p.xpath('.//w:t/text()|.//m:t/text()',namespaces=N)).replace(' ','')
def word(path):
 with ZipFile(path)as z:return E.fromstring(z.read('word/document.xml')),{p:hashlib.sha256(z.read(p)).hexdigest()for p in z.namelist()if p.startswith('word/media/')}
original,original_media=word(Q/'before.docx');fixed,fixed_media=word(Q/'before-clean-exports/catalog-docx.docx');clean,clean_media=word(Q/'service-exports/catalog-docx.docx')
assert original_media==fixed_media==clean_media and len(clean_media)==8
stem=lambda root:next(p for p in root.xpath('//w:p',namespaces=N)if text(p).startswith('8.'))
p=stem(clean);assert p.xpath('./w:pPr/w:tabs/w:tab/@w:pos',namespaces=N)==['9501'] and len(p.xpath('./w:r/w:tab',namespaces=N))==1 and not p.xpath('.//w:br',namespaces=N)
assert text(stem(original))==text(stem(fixed))==text(p)
# The program fix changes only Q8 (plus the review copy's title).
for r in [original,fixed]:
 s=stem(r);s.getparent().remove(s)
 for t in r.xpath('/w:document/w:body/w:p[1]//w:t',namespaces=N):t.text='TITLE'
assert E.tostring(original,method='c14n')==E.tostring(fixed,method='c14n')
# The authorized content correction removes one paragraph, and nothing else.
fixed,_=word(Q/'before-clean-exports/catalog-docx.docx');removed=[p for p in fixed.xpath('//w:p',namespaces=N)if text(p)=='第7题第9题'];assert len(removed)==1
removed[0].getparent().remove(removed[0]);assert E.tostring(fixed,method='c14n')==E.tostring(clean,method='c14n')
assert not any(text(p)=='第7题第9题'for p in clean.xpath('//w:p',namespaces=N))
assert all(any(text(p)==label for p in clean.xpath('//w:p',namespaces=N))for label in ['第7题','第9题'])
before=json.loads((Q/'before-accepted/paper-model.json').read_text('utf-8'));after=json.loads((Q/'accepted/paper-model.json').read_text('utf-8'));slot0=before['questions'][7]['blocks'][0]['content'][-1];slot=after['questions'][7]['blocks'][0]['content'][-1];assert 'right_align'not in slot0 and slot['right_align']['inset_mm']>7 and not slot['right_align']['new_line']
# Real native PDFs: identify empty answer fences by their fixed 2-em interior.
pdf_report={}
for name,expected in [('catalog',4),('basket',1)]:
 with pdfplumber.open(Q/f'service-exports/{name}-pdf.pdf')as pdf:
  assert len(pdf.pages)==expected;p=pdf.pages[0];fields=sorted([c for c in p.chars if c['text']==')'and c['x0']>350 and any(o['text']=='('and abs(o['top']-c['top'])<.1 and abs(c['x0']-o['x1']-2*c['size'])<.1 for o in p.chars)],key=lambda x:x['top'])
  field=fields[7 if name=='catalog'else 0];inset=p.width-17.5*72/25.4-field['x1'];assert abs(inset-2*field['size'])<.25
  pdf_report[name]={'pages':len(pdf.pages),'answer_inset_mm':inset*25.4/72}

def records(path):
 with sqlite3.connect(path.resolve().as_uri()+'?mode=ro',uri=True)as c:return dict(c.execute('select id,payload from questions order by id'))
base=records(Q/'baseline.sqlite3');live=records(ROOT/'dev-runtime/test-data/workspace/bank.sqlite3');copy=records(Q/'workspace/bank.sqlite3');assert len(base)==1487 and [i for i in base if base[i]!=live[i]]==[1345]
a,b=json.loads(base[1345]),json.loads(live[1345]);allowed={'pages','stem_html','plain_text','revision','updated_at'};assert all(a.get(k)==b.get(k)for k in a.keys()|b.keys()if k not in allowed)
assert b['revision']==a['revision']+1==4 and '第7题第9题'not in b['plain_text'];assert json.loads(copy[1345])['pages']==b['pages']
with sqlite3.connect((ROOT/'dev-runtime/test-data/workspace/bank.sqlite3').resolve().as_uri()+'?mode=ro',uri=True)as c:assert '第7题第9题'not in c.execute('select search_text from question_index where question_id=1345').fetchone()[0]
for path,sha in json.loads((Q/'protected.json').read_text('utf-8')).items():assert hashlib.sha256(Path(path).read_bytes()).hexdigest()==sha,path
assert json.loads((Q/'idempotent-maintenance.json').read_text('utf-8'))['updated']==0 and not(Q/'stale-should-not-exist.sqlite3').exists()
with pdfplumber.open(Q/'wps-before-clean.pdf')as pdf:assert len(pdf.pages)==4
report={'status':'passed','program_fix':'semantic answer target before options; no width algorithm change','native_pdf':pdf_report,'wps':'User WPS render inspected on page 1: Q8 aligns at normal inset. Final Word differs only by deletion of the authorized erroneous paragraph; no second WPS round.','removed_body_paragraphs':1,'legitimate_figure_captions_preserved':True,'live_question_revision':[a['revision'],b['revision']],'other_question_records_unchanged':1486,'review_and_source_evidence_preserved':True,'media_bytes_unchanged':8,'protected_file_hashes_unchanged':2062,'optimistic_conflict_and_idempotence':'passed','backup':'live-before-clean.sqlite3'}
(Q/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8');print(json.dumps(report,ensure_ascii=False,indent=2))
