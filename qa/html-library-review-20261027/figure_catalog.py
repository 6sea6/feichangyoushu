from pathlib import Path
import json,zipfile,re,io
from lxml import html
from PIL import Image,ImageDraw,ImageFont
import fitz
ROOT=Path(__file__).resolve().parent
with zipfile.ZipFile('D:/实验/wen/全部题库.zip') as z:
 m=json.loads(z.read('manifest.json'));records=[]
 for q in m['questions']:
  specs={f['id']:f for f in q.get('print_layout',{}).get('figures',[])}
  for p in q['pages']:
   d=html.fromstring('<main>'+p['html']+'</main>')
   for g in d.xpath('.//*[contains(concat(" ",normalize-space(@class)," ")," figure-group ")]'):
    i=g.xpath('.//img')[0];id=g.get('data-figure-id');spec=specs.get(id,{})
    records.append({'n':len(records),'page':p['id'],'id':id,'src':i.get('src'),'grid':spec.get('panel_grid'),'role':spec.get('role'),'classes':g.get('class')})
 out=ROOT/'figure-contact';out.mkdir(exist_ok=True)
 font=ImageFont.truetype('C:/Windows/Fonts/arial.ttf',16)
 for offset in range(0,len(records),24):
  sheet=Image.new('RGB',(1920,1680),'#ddd');draw=ImageDraw.Draw(sheet)
  for n,r in enumerate(records[offset:offset+24]):
   x=n%4*480;y=n//4*280;raw=z.read(r['src'].lstrip('/'))
   if r['src'].endswith('.svg'):
    doc=fitz.open(stream=raw,filetype='svg');pix=doc[0].get_pixmap(matrix=fitz.Matrix(1,1));im=Image.open(io.BytesIO(pix.tobytes('png')))
   else:im=Image.open(io.BytesIO(raw))
   im=im.convert('RGB');im.thumbnail((460,235));sheet.paste(im,(x+(480-im.width)//2,y+40))
   draw.text((x+6,y+3),f'{r["n"]} {r["id"]}',font=font,fill='black')
   draw.text((x+6,y+22),f'{r["role"]} {r["grid"]}',font=font,fill='blue')
  sheet.save(out/f'{offset//24:03d}.jpg',quality=90)
 (ROOT/'figure-catalog.json').write_text(json.dumps(records,ensure_ascii=False,indent=2),encoding='utf-8')
print('catalog',len(records),flush=True)
