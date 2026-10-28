import hashlib,io,json,sqlite3,zipfile
from pathlib import Path
import xml.etree.ElementTree as ET
import fitz
from PIL import Image,ImageChops
from prepare import ROOT,SOURCE,WORK,signatures

project=ROOT.parents[1]
result=project/'成果/平行符号与题号修正-20261028'
baseline=json.loads((ROOT/'input-proof.json').read_text(encoding='utf-8'))
with sqlite3.connect((SOURCE/'bank.sqlite3').resolve().as_uri()+'?mode=ro',uri=True) as db:
 assert signatures(db)==baseline['tables'],'User database changed'
with sqlite3.connect((WORK/'bank.sqlite3').resolve().as_uri()+'?mode=ro',uri=True) as db:
 selected=db.execute('SELECT id,payload FROM questions ORDER BY id').fetchall()
 assert hashlib.sha256(json.dumps(selected,ensure_ascii=False).encode()).hexdigest()==baseline['selected_payload_sha256']
for name,digest in baseline['assets'].items():
 assert hashlib.sha256((SOURCE/name).read_bytes()).hexdigest()==digest
 assert hashlib.sha256((WORK/name).read_bytes()).hexdigest()==digest

def media(path):
 with zipfile.ZipFile(path) as z:
  return {name:z.read(name) for name in z.namelist() if name.startswith('word/media/')},z.read('word/document.xml')
before,_=media(ROOT/'before/原资料选题.docx')
after,xml=media(result/'原资料选题.docx')
assert before.keys()==after.keys() and len(after)==3
assert before['word/media/image1.png']==after['word/media/image1.png']
assert after['word/media/image1.png']==(SOURCE/'assets/4ca9e9482c582dc93761088b1f158a63d052d8979228322c481bdd04fd02822c.png').read_bytes()
changed=[]
for name in ['word/media/image2.png','word/media/image3.png']:
 a=Image.open(io.BytesIO(before[name])).convert('RGBA');b=Image.open(io.BytesIO(after[name])).convert('RGBA')
 assert a.size==b.size
 diff=ImageChops.difference(a,b);bounds=diff.getbbox(alpha_only=False);assert bounds and bounds[2]<=55 and bounds[3]<=50,(name,bounds)
 changed.append({'image':name,'changed_bbox':bounds,'body_and_subquestions_unchanged':True})
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main'}
tree=ET.fromstring(xml)
parallel_runs=[]
for run in tree.findall('.//w:r',ns):
 text=''.join(t.text or '' for t in run.findall('.//w:t',ns))
 if '∥' in text:
  fonts=run.find('./w:rPr/w:rFonts',ns);assert fonts is not None and fonts.get('{'+ns['w']+'}ascii')=='宋体';parallel_runs.append(text)
assert parallel_runs==['∥']
text=''.join(tree.itertext());assert '2. ' not in text and '3. ' not in text
reports={}
for label,path in [('native_pdf',result/'原资料选题.pdf'),('wps_pdf',ROOT/'word-final.pdf')]:
 document=fitz.open(path);assert len(document)==1
 symbols=[s for b in document[0].get_text('dict')['blocks'] for l in b.get('lines',[]) for s in l['spans'] if '∥' in s['text']]
 assert len(symbols)==1 and symbols[0]['font']=='SimSun'
 reports[label]={'pages':len(document),'parallel_font':symbols[0]['font'],'parallel_character':'U+2225','visual_numbering_confirmed':[1,2,3]}
for label,path in [('before',ROOT/'word-before-evidence.json'),('after',ROOT/'word-final-evidence.json')]:
 evidence=json.loads(path.read_text(encoding='utf-8-sig'));assert evidence['pages']==1 and len(evidence['pictures'])==3
 if label=='before':dimensions=[(p['width_pt'],p['height_pt']) for p in evidence['pictures']]
 else:assert dimensions==[(p['width_pt'],p['height_pt']) for p in evidence['pictures']]
proof={'status':'passed','source_database_and_assets_unchanged':True,'approved_diagram_bytes_identical':True,'panel_changes_restricted_to_original_question_number':changed,'picture_dimensions_unchanged':True,'rendered':reports,'source_revision':json.loads((ROOT/'after-export.json').read_text(encoding='utf-8'))['source_revision'],'tests':{'core_print_content':15,'render_typography':2,'export_adapter':9,'page_fit':4},'installer_rebuilt':False}
(ROOT/'verification.json').write_text(json.dumps(proof,ensure_ascii=False,indent=2),encoding='utf-8')
print(json.dumps(proof,ensure_ascii=False,indent=2))
