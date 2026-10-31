from pathlib import Path
import fitz,json,re
from PIL import Image,ImageDraw
W=Path('制作/测试-20261030'); names=['第14周周末作业','月考02试卷','初一年级数学学科集中作业','初一年级数学学科期末模拟集中练习','第1次月考','第8周周末作业 (1)','第10周周末作业']
inv=[]
for k,n in enumerate(names):
 d=fitz.open(Path.home()/'Downloads'/(n+'.pdf')); pics=[]; pages=[]
 for i,p in enumerate(d):
  pix=p.get_pixmap(matrix=fitz.Matrix(1,1)); im=Image.frombytes('RGB',[pix.width,pix.height],pix.samples); pics.append(im)
  lines=[]
  for b in p.get_text('dict')['blocks']:
   for l in b.get('lines',[]):
    t=''.join(s['text'] for s in l['spans']); x,y,_,_=l['bbox']
    if re.match(r'^\d{1,2}[.．、]',t.strip()) and x<100:lines.append({'text':t,'x':x,'y':y})
  pages.append({'page':i+1,'starts':lines,'images':len(p.get_images())})
 sheet=Image.new('RGB',(1192,1684),'#dddddd')
 for i,im in enumerate(pics): sheet.paste(im.resize((595,841)),((i%2)*596,(i//2)*842))
 sheet.save(W/f'source-{k+1}.jpg');inv.append({'id':f'test{k+1}','name':n,'pages':pages})
(W/'inventory.json').write_text(json.dumps(inv,ensure_ascii=False,indent=2),encoding='utf-8')
print(json.dumps(inv,ensure_ascii=False))
