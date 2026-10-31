from pathlib import Path
from zipfile import ZipFile
from lxml import etree
from collections import Counter
from PIL import Image
import json,hashlib,sqlite3,logging,pdfplumber,re,shutil
logging.getLogger('pdfminer').setLevel(logging.ERROR)
QA=Path(__file__).resolve().parent;ROOT=QA.parents[1]
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','m':'http://schemas.openxmlformats.org/officeDocument/2006/math'}
def read(path):
 with ZipFile(path) as z:
  return etree.fromstring(z.read('word/document.xml')),{n:z.read(n) for n in z.namelist() if n.startswith('word/media/')}
before,before_assets=read(QA/'accepted/before.docx');after,after_assets=read(QA/'accepted/after.docx')
assert Counter(before.xpath('//w:t/text()',namespaces=ns))==Counter(after.xpath('//w:t/text()',namespaces=ns))
assert [etree.tostring(n) for n in before.xpath('//m:oMath',namespaces=ns)]==[etree.tostring(n) for n in after.xpath('//m:oMath',namespaces=ns)]
assert before_assets==after_assets
control,_=read(QA/'accepted/context.docx');normal,_=read(QA/'交付/连续填空题-修正版.docx')
assert control.xpath('//w:t/text()',namespaces=ns)[1:]==normal.xpath('//w:t/text()',namespaces=ns)[1:]
assert [etree.tostring(n) for n in control.xpath('//m:oMath',namespaces=ns)]==[etree.tostring(n) for n in normal.xpath('//m:oMath',namespaces=ns)]
report={'text_math_and_picture_bytes_unchanged':True,'normal_catalog_word_matches_control_body':True,'renders':{}}
paths={'before':QA/'word-accepted/before.pdf','after':QA/'word-accepted/after.pdf','context':QA/'word-accepted/context.pdf','normal_word':QA/'word-交付/连续填空题-修正版.pdf','native_after':QA/'native-after/prototype.pdf','basket_pdf':QA/'交付/连续填空题-题篮.pdf','choice_word':QA/'word-choice/accepted/choice.pdf','choice_native':QA/'native-choice/prototype.pdf'}
for name,path in paths.items():
 with pdfplumber.open(path) as doc:
  assert len(doc.pages)==1;page=doc.pages[0];assert len(page.images)==1
  image=page.images[0];owner=4 if name in ['normal_word','context','basket_pdf'] else 1;following=owner+1
  following_label=page.search(r'(?<!\d)'+str(following)+r'\.')[0]
  if name!='before':assert following_label['top']<image['bottom'],(name,following_label['top'],image['bottom'])
  caption=page.search(r'第\s*'+str(owner)+r'\s*题');assert len(caption)==1 and caption[0]['top']>=image['bottom']
  expected=6 if name in ['normal_word','context','basket_pdf'] else 2
  for number in range(1,expected+1):assert len(page.search(r'(?<!\d)'+str(number)+r'\.'))==1
  report['renders'][name]={'pages':1,'next_question_top_pt':round(following_label['top'],3),'picture_bottom_pt':round(image['bottom'],3),'caption_owner':owner}
report['next_question_moved_up_mm']=round((report['renders']['before']['next_question_top_pt']-report['renders']['after']['next_question_top_pt'])*25.4/72,2)
c=sqlite3.connect((ROOT/'dev-runtime/test-data/workspace/bank.sqlite3').as_uri()+'?mode=ro',uri=True)
current={str(i):hashlib.sha256(s.encode()).hexdigest() for i,s in c.execute('select id,payload from questions')};c.close()
assert current==json.loads((QA/'live-before.json').read_text('utf-8'))
protected=json.loads((ROOT/'qa/table-pair-20261030/before.json').read_text('utf-8'))['protected']
for name,digest in protected.items():
 with Path(name).open('rb') as file:assert hashlib.file_digest(file,'sha256').hexdigest()==digest,name
for name,digest in json.loads((QA/'assets-before.json').read_text('utf-8')).items():assert hashlib.sha256(Path(name).read_bytes()).hexdigest()==digest
report.update(live_questions_unchanged=len(current),protected_files_unchanged=len(protected),build_sha256=hashlib.sha256((ROOT/'dev-runtime/feichang-math.exe').read_bytes()).hexdigest())
(QA/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8')
Image.open(QA/'normal-word.png').crop((80,560,1120,820)).save(QA/'交付/图旁空白调整效果.png')
shutil.copyfile(QA/'word-交付/连续填空题-修正版.pdf',QA/'交付/连续填空题-WPS渲染.pdf')
print(json.dumps(report,ensure_ascii=True))
