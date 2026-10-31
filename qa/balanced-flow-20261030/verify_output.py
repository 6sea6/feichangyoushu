from pathlib import Path
from zipfile import ZipFile
from lxml import etree
from PIL import Image
import json,hashlib,pdfplumber,logging,re,shutil
from verify_records import verify
logging.getLogger('pdfminer').setLevel(logging.ERROR)
QA=Path(__file__).resolve().parent;ROOT=QA.parents[1]
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','m':'http://schemas.openxmlformats.org/officeDocument/2006/math'}
def word(path):
    with ZipFile(path) as z:
        tree=etree.fromstring(z.read('word/document.xml'))
        return tree,{n:z.read(n) for n in z.namelist() if n.startswith('word/media/')}
old,media=word(QA/'first-pass/real.docx');current,newmedia=word(QA/'交付/自然断行与题图借位-目录.docx')
assert media==newmedia
def text(tree):
    title=tree.find('w:body/w:p',ns)
    return ''.join(tree.xpath('//w:t/text()',namespaces=ns))[len(''.join(title.xpath('.//w:t/text()',namespaces=ns))):].replace('第4题','').replace('第 4 题','')
assert text(old)==text(current)
assert [etree.tostring(n) for n in old.xpath('//m:oMath',namespaces=ns)]==[etree.tostring(n) for n in current.xpath('//m:oMath',namespaces=ns)]
a=json.loads((QA/'accepted/real-model.json').read_text('utf-8'));b=json.loads((QA/'accepted/renamed-model.json').read_text('utf-8'))
assert a['short_flows']==b['short_flows']
report={'catalog_word_text_math_media_unchanged':True,'identity_invariant':True,'renders':{}}
for name,path in [('wps',QA/'word-交付/自然断行与题图借位-目录.pdf'),('native',QA/'native-accepted/prototype.pdf'),('basket_native',QA/'native-basket-accepted/prototype.pdf')]:
    with pdfplumber.open(path) as d:
        assert len(d.pages)==1;page=d.pages[0];assert len(page.images)==1
        image=page.images[0];owner=page.search(r'(?<!\d)4\.')[0];following=page.search(r'(?<!\d)5\.')[0]
        own_chars=[c for c in page.chars if c['top']>=owner['top']-1 and c['bottom']<following['top'] and c['x1']<image['x0']]
        bottom=max(c['bottom'] for c in own_chars);center=(image['top']+image['bottom'])/2
        assert owner['top']<=center<=bottom,(name,owner['top'],center,bottom)
        caption=page.search(r'第\s*4\s*题');assert len(caption)==1 and caption[0]['top']>=image['bottom']
        for n in range(1,7):assert len(page.search(r'(?<!\d)'+str(n)+r'\.'))==1
        assert following['top']<caption[0]['bottom']
        report['renders'][name]={'pages':1,'picture_top_pt':round(image['top'],2),'picture_bottom_pt':round(image['bottom'],2),'picture_center_pt':round(center,2),'owner_body_range_pt':[round(owner['top'],2),round(bottom,2)],'next_question_top_pt':round(following['top'],2),'caption_below_and_belongs_to_owner':True}
report['live_workspace']=verify(ROOT/'dev-runtime/test-data/workspace')
report['live_repeat']=json.loads((QA/'live-repeat.json').read_text('utf-8'))
report['build_sha256']=hashlib.sha256((ROOT/'dev-runtime/feichang-math.exe').read_bytes()).hexdigest()
report['ui_boundary']='User stopped desktop control after initial catalog Word/WPS and basket PDF exports; final basket-input correction and PDF typography were rechecked via public input/print pipeline and background native PDF commands. No further desktop control.'
(QA/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8')
shutil.copyfile(QA/'native-accepted/prototype.pdf',QA/'交付/自然断行与题图借位-原生PDF.pdf')
shutil.copyfile(QA/'native-basket-accepted/prototype.pdf',QA/'交付/自然断行与题图借位-题篮-修正后.pdf')
shutil.copyfile(QA/'word-交付/自然断行与题图借位-目录.pdf',QA/'交付/自然断行与题图借位-WPS渲染.pdf')
Image.open(QA/'normal-word.png').crop((80,300,1060,735)).save(QA/'交付/断行与图旁空白-Word.png')
Image.open(QA/'native-basket-accepted/page.png').crop((80,300,1060,735)).save(QA/'交付/断行与图旁空白-PDF.png')
print(json.dumps(report,ensure_ascii=True))
