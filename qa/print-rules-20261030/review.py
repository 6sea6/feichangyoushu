from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from pypdf import PdfReader
from PIL import Image,ImageDraw,ImageFont
import subprocess,shutil,json,sys
sys.stdout.reconfigure(encoding='utf-8',errors='backslashreplace')
QA=Path(__file__).resolve().parent
stage=sys.argv[1] if len(sys.argv)>1 else 'after'
jobs=[];counts={}
for group in ['before',stage,'word-before','word-'+stage]:
    counts[group]={}
    for i,p in enumerate(sorted((QA/group).glob('*.pdf')),1):
        r=PdfReader(p);counts[group][p.stem]=len(r.pages)
        if group in [stage,'word-'+stage]:
            folder=QA/'review'/group/str(i);folder.mkdir(parents=True,exist_ok=True);jobs.append((p,folder))
def render(job):
    pdf,out=job
    subprocess.run([shutil.which('pdftoppm'),'-scale-to','1400','-png',str(pdf),str(out/'page')],check=True,capture_output=True)
with ThreadPoolExecutor(max_workers=4) as pool:list(pool.map(render,jobs))
font=ImageFont.truetype('C:/Windows/Fonts/msyh.ttc',18)
for i,p in enumerate(sorted((QA/stage).glob('*.pdf')),1):
    n=max(counts[g][p.stem] for g in [stage,'word-'+stage]);sheet=Image.new('RGB',(n*335,1020),'#ddd');d=ImageDraw.Draw(sheet)
    for row,group in enumerate([stage,'word-'+stage]):
        d.text((5,row*510+2),p.stem+(' 原生PDF' if row==0 else ' Word/WPS'),font=font,fill='black')
        for col,img in enumerate(sorted((QA/'review'/group/str(i)).glob('page-*.png'))):
            im=Image.open(img).convert('RGB');im.thumbnail((327,470));sheet.paste(im,(col*335+4,row*510+31))
    sheet.save(QA/'review'/f'{stage}-paper-{i}.png')
(QA/'page-counts.json').write_text(json.dumps(counts,ensure_ascii=False,indent=2),'utf-8')
print(json.dumps(counts,ensure_ascii=False))
