from pathlib import Path
import json
from PIL import Image,ImageDraw,ImageFont
root=Path(__file__).resolve().parent
pages=json.loads((root/'before/pages.json').read_text(encoding='utf-8'))
lookup={p['id']:i for i,p in enumerate(pages)}
records=json.loads((root/'all-repairs.json').read_text(encoding='utf-8'))
records.sort(key=lambda r:lookup[r['id']])
out=root/'all-sized/contact';out.mkdir(exist_ok=True)
font=ImageFont.truetype('C:/Windows/Fonts/arial.ttf',16)
for offset in range(0,len(records),24):
 sheet=Image.new('RGB',(1920,1764),'#bbb');draw=ImageDraw.Draw(sheet)
 for n,r in enumerate(records[offset:offset+24]):
  x=n%4*480;y=n//4*294;i=lookup[r['id']]
  im=Image.open(root/'all-sized/screens'/f'{i}.jpg');im.thumbnail((480,270));sheet.paste(im,(x,y+24))
  draw.text((x+4,y+3),f'{i} {r["id"]}',font=font,fill='black')
 sheet.save(out/f'{offset//24:03d}.jpg',quality=90)
print('sheets',len(list(out.glob('*.jpg'))))
