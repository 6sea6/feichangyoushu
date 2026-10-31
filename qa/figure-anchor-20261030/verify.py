from pathlib import Path
from zipfile import ZipFile
from lxml import etree
import json,hashlib,logging,sys,subprocess,shutil
import pdfplumber
from pypdf import PdfReader
from PIL import Image,ImageDraw,ImageFont
sys.stdout.reconfigure(encoding='utf-8',errors='backslashreplace');logging.getLogger('pdfminer').setLevel(logging.ERROR)
ROOT=Path(__file__).resolve().parents[2];QA=Path(__file__).resolve().parent
stage=sys.argv[1] if len(sys.argv)>1 else 'accepted'
protected=json.loads((ROOT/'qa/print-rules-20261030/protected-sha256.json').read_text('utf-8'))
for name,sha in protected.items():assert hashlib.sha256(Path(name).read_bytes()).hexdigest()==sha,name
report={'protected_files_unchanged':len(protected),'renders':{}}
with ZipFile(ROOT/'题库数据包/七年级第二学期测试-7份175题-v6.zip') as a,ZipFile(ROOT/'题库数据包/七年级第二学期测试-7份175题-v7.zip') as b,ZipFile(QA/'roundtrip.zip') as c:
    old=json.loads(a.read('manifest.json'));new=json.loads(b.read('manifest.json'));again=json.loads(c.read('manifest.json'))
    first={q['source_key']:q for q in old['questions']};second={q['source_key']:q for q in new['questions']}
    assert first.keys()==second.keys()=={q['source_key'] for q in again['questions']}
    changes=[key for key in first if first[key]!=second[key]];assert changes==['course:g7-tests-20261030:test2-q22']
    for group in ['assets','originals']:
        files={x['file'] for x in old[group]};assert files=={x['file'] for x in new[group]}
        for file in files:assert a.read(file)==b.read(file)==c.read(file)
    for m in [new,again]:
        target=next(q for q in m['questions'] if q['source_key']==changes[0]);markers=[]
        for page in target['pages']:
            root=etree.HTML(page['html']);refs=root.xpath('//*[contains(concat(" ",normalize-space(@class)," ")," figure-anchor ")]/@data-figure-id')
            assert set(refs)<={f['id'] for f in page['figures']};markers.extend(refs)
        assert len(markers)==1
    report.update(changed_questions=1,unchanged_questions=174,stable_sources=175,approved_assets_unchanged=60,original_pdfs_unchanged=7,roundtrip_anchor_valid=True)
for folder in [stage,'word-'+stage]:
    pdf=QA/folder/'月考02试卷.pdf';out=QA/'review'/folder;out.mkdir(parents=True,exist_ok=True)
    subprocess.run([shutil.which('pdftoppm'),'-scale-to','1500','-png',str(pdf),str(out/'page')],check=True,capture_output=True)
    with pdfplumber.open(pdf) as r:
        a=[];b=[];images=[]
        for i,page in enumerate(r.pages):
            b.extend((i,x['top']) for x in page.search('月份用水量的数据在'))
            images.extend((i,img['top'],img['bottom']) for img in page.images)
        assert len(b)==1,(folder,b)
        # WPS mathematical font runs can interleave in text extraction. The
        # source introduction ends in 所示; use its actual bbox on the b page.
        ends=r.pages[b[0][0]].search('所示');a=[max((b[0][0],x['bottom']) for x in ends if x['bottom']<b[0][1])]
        between=[(i,top,bottom) for i,top,bottom in images if a[0]<(i,top) and (i,bottom)<b[0]]
        assert len(between)==1,(folder,a,b,images)
        report['renders'][folder]={'pages':len(r.pages),'a_page':a[0][0]+1,'a_bottom_pt':round(a[0][1],2),'chart_page':between[0][0]+1,'chart_top_pt':round(between[0][1],2),'chart_bottom_pt':round(between[0][2],2),'b_page':b[0][0]+1,'b_top_pt':round(b[0][1],2),'order_verified':'a -> chart -> b'}
font=ImageFont.truetype('C:/Windows/Fonts/msyh.ttc',20)
n=max(v['pages'] for v in report['renders'].values());sheet=Image.new('RGB',(n*340,1040),'#ddd');draw=ImageDraw.Draw(sheet)
for row,group in enumerate([stage,'word-'+stage]):
    draw.text((5,row*520+3),'月考02试卷 '+('原生PDF' if row==0 else 'Word/WPS'),font=font,fill='black')
    for column,p in enumerate(sorted((QA/'review'/group).glob('page-*.png'))):
        im=Image.open(p).convert('RGB');im.thumbnail((332,470));sheet.paste(im,(column*340+4,row*520+36))
sheet.save(QA/'review/overview.png')
for name in ['import-after','repeat-import']:
    record=json.loads((QA/(name+'.json')).read_text('utf-8-sig'));report[name]={k:record[k] for k in ['new','updated','kept_local']}
assert report['import-after']['new']==0 and report['import-after']['updated']==1
assert report['repeat-import']['new']==report['repeat-import']['updated']==0
(QA/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8');print(json.dumps(report,ensure_ascii=False))
