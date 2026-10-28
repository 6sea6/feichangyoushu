from pathlib import Path
from PIL import Image,ImageDraw,ImageFont
import json,sys
r=Path(__file__).resolve().parent
rows=sorted(json.loads((r/'layouts.json').read_text(encoding='utf8')),key=lambda x:x['index'])
out=r/'contact';out.mkdir(exist_ok=True)
font=ImageFont.truetype('C:/Windows/Fonts/arial.ttf',15)
for offset in range(0,len(rows),24):
 sheet=Image.new('RGB',(1920,1764),'#ccc');draw=ImageDraw.Draw(sheet)
 for n,row in enumerate(rows[offset:offset+24]):
  x=n%4*480;y=n//4*294;im=Image.open(r/'draft/screens'/(row['id']+'.jpg'));im.thumbnail((480,270));sheet.paste(im,(x,y+24));draw.text((x+4,y+3),f'{offset+n} {row["id"]}',font=font,fill='black')
 sheet.save(out/f'{offset//24:03d}.jpg',quality=92)
print('Contact sheets updated')
